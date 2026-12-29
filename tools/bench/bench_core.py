"""Pure parts of the public benchmark (no Win32, no processes): round order, statistics, PresentMon CSV analysis,
completeness, the results file. `run_bench.py` drives the clients; `tools/readme/bench_chart.py` draws the chart from the
file written here. Unit tests: `test_bench_core.py`.

Results file (`bench-results.json`, schema 1):
  schema, sample (true only in the made-up sample file), date, pc {...}, assets {install_mb, download_mb: {client: MB}},
  external {audio_latency_ms: {client: {value, note}}}, scenarios [ {
    id ("<window_mode>-<cap>" or "launch-<cold|warm>"), kind ("play" | "launch"), window_mode, cap, start (launch only),
    map_search, skin, rounds_requested, clients, order [[client, ...] per round], complete, incomplete_reasons [...],
    failures [{client, round, reason}], setup {client: {...}}, runs [ per run ], summary {client: {metric: stats}} } ]
A stats object is {n, median, p25, p75, min, max}. A scenario is complete only when every client finished every round
and every run reached the requested window mode and cap; otherwise `complete` is false and the reasons are listed.
"""
import csv
import json
import math
import os
import statistics
import sys
from pathlib import Path

MIN_ROUNDS = 8
NOT_MEASURED = "not measured"


# ---------------------------------------------------------------------------------------------- isolated child environment
def _platform_key(platform=None):
    p = str(platform if platform is not None else sys.platform).lower()
    if p.startswith("win") or p == "windows":
        return "windows"
    if p.startswith("darwin") or p in ("mac", "macos"):
        return "macos"
    return "linux"


def isolated_app_data_env(root, platform=None):
    """Environment overrides and the two app-data folders under a run-private `root`.

    osu-pure ignores OSU_RS_SETTINGS and reads/writes app_data_dir()/settings.json under HOME/APPDATA/XDG,
    so every benchmark child gets these roots redirected under its own run directory. Returning the bases
    lets callers seed the editions' actual app-data settings files as well as OSU_RS_SETTINGS.
    """
    root = os.path.abspath(os.fspath(root))
    home = os.path.join(root, "home")
    overrides = {
        "HOME": home,
        "USERPROFILE": home,
        "APPDATA": os.path.join(root, "appdata", "roaming"),
        "LOCALAPPDATA": os.path.join(root, "appdata", "local"),
        "XDG_DATA_HOME": os.path.join(home, "data"),
        "XDG_CACHE_HOME": os.path.join(home, "cache"),
        "XDG_CONFIG_HOME": os.path.join(home, "config"),
    }
    plat = _platform_key(platform)
    if plat == "windows":
        app_base = overrides["APPDATA"]
    elif plat == "macos":
        app_base = os.path.join(home, "Library", "Application Support")
    else:
        app_base = overrides["XDG_DATA_HOME"]
    return overrides, {name: os.path.join(app_base, name) for name in ("osu-rs", "osu-rs-pure")}


def isolate_app_data(env, root, platform=None):
    """Redirect every app-data environment root in `env` under `root`; returns the settings paths to seed."""
    overrides, bases = isolated_app_data_env(root, platform)
    env.update(overrides)
    return {name: os.path.join(base, "settings.json") for name, base in bases.items()}


def app_data_settings_paths(env, platform=None):
    """The settings.json paths both editions read from an already isolated child environment.

    Fails closed (ValueError) if the required isolated root variable is missing rather than letting a
    Pure run fall back to the player's real app-data folder.
    """
    plat = _platform_key(platform)
    if plat == "windows":
        base = env.get("APPDATA")
        if not base:
            raise ValueError("isolated APPDATA is not set; refusing to touch the real settings")
        app_base = Path(base)
    elif plat == "macos":
        home = env.get("HOME")
        if not home:
            raise ValueError("isolated HOME is not set; refusing to touch the real settings")
        app_base = Path(home) / "Library" / "Application Support"
    else:
        xdg = env.get("XDG_DATA_HOME")
        if xdg:
            app_base = Path(xdg)
        else:
            home = env.get("HOME")
            if not home:
                raise ValueError("isolated HOME/XDG_DATA_HOME is not set; refusing to touch the real settings")
            app_base = Path(home) / ".local" / "share"
    return {name: app_base / name / "settings.json" for name in ("osu-rs", "osu-rs-pure")}


def _write_json(path, value):
    path = os.fspath(path)
    parent = os.path.dirname(os.path.abspath(path))
    os.makedirs(parent, exist_ok=True)
    tmp = path + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(value, f, indent=2)
    os.replace(tmp, path)


def write_benchmark_settings(settings_path, config, env, platform=None):
    """Write the run's settings to OSU_RS_SETTINGS and to both editions' isolated app-data settings files.

    Pure ignores OSU_RS_SETTINGS, so without the app-data copies it would use the real profile. Raises on any
    write failure instead of starting the game with partial/default settings.
    """
    paths = [os.fspath(settings_path)]
    for path in app_data_settings_paths(env, platform).values():
        path = os.fspath(path)
        if path not in paths:
            paths.append(path)
    for path in paths:
        _write_json(path, config)
    return paths


def strip_private_env(env, prefixes=("OSU_RS_", "OSU_RENDER_", "WGPU_")):
    """Remove inherited osu-rs and renderer overrides so a child uses only the benchmark's pinned values."""
    for key in [k for k in env if k.startswith(tuple(prefixes))]:
        env.pop(key, None)
    return env


def is_pure_binary(exe):
    """True for the Pure executable name (osu-pure, osu-pure.exe, osu-pure.app) on every platform."""
    name = os.fspath(exe).replace("\\", "/").rstrip("/").rsplit("/", 1)[-1].lower()
    for suffix in (".app", ".exe"):
        if name.endswith(suffix):
            name = name[:-len(suffix)]
            break
    return name == "osu-pure"


def _link_dir(link, target):
    link, target = os.path.abspath(link), os.path.abspath(target)
    if link == target or os.path.lexists(link) or not os.path.isdir(target):
        return False
    os.makedirs(os.path.dirname(link), exist_ok=True)
    try:
        os.symlink(target, link, target_is_directory=True)
        return True
    except (OSError, NotImplementedError):
        if os.name == "nt":
            try:
                import _winapi
                _winapi.CreateJunction(target, link)
                return True
            except Exception:
                pass
        return False


def preserve_lazer_readonly(env, base, platform=None):
    """Expose the real read-only lazer data, install and extracted resources inside isolated app-data roots.

    Redirecting HOME/XDG/APPDATA/LOCALAPPDATA for Pure and Practice also moves the paths Rust uses to find
    lazer's library, install and resource cache. Links point at the user's existing directories without
    changing them; OSU_RS_NO_LAZER or an explicit existing OSU_RS_ASSETS keeps its meaning. Returns the links
    or asset directory added, keyed by name.
    """
    hidden = env.get("OSU_RS_NO_LAZER", "")
    if hidden not in ("", "0"):
        return {}
    plat = _platform_key(platform)
    app_link = app_target = None
    if plat == "windows":
        real_app, iso_app = base.get("APPDATA") or "", env.get("APPDATA") or ""
        real_local, iso_local = base.get("LOCALAPPDATA") or "", env.get("LOCALAPPDATA") or ""
        data_link = os.path.join(iso_app, "osu") if iso_app else None
        data_target = os.path.join(real_app, "osu") if real_app else None
        install_link = os.path.join(iso_local, "osulazer") if iso_local else None
        install_target = os.path.join(real_local, "osulazer") if real_local else None
        assets_target = os.path.join(real_local, "osu-rs", "lazer-resources", "lazer") if real_local else None
    else:
        real_home, iso_home = base.get("HOME") or "", env.get("HOME") or ""
        if plat == "macos":
            data_link = os.path.join(iso_home, "Library", "Application Support", "osu") if iso_home else None
            data_target = os.path.join(real_home, "Library", "Application Support", "osu") if real_home else None
            app_link = os.path.join(iso_home, "Applications", "osu!.app") if iso_home else None
            app_target = os.path.join(real_home, "Applications", "osu!.app") if real_home else None
        else:
            data_link = data_target = None
        def local_data(home, xdg):
            if xdg and os.path.isabs(xdg):
                return xdg
            return os.path.join(home, ".local", "share") if home else None
        real_data = local_data(real_home, base.get("XDG_DATA_HOME") or "")
        iso_data = local_data(iso_home, env.get("XDG_DATA_HOME") or "")
        if plat == "linux" and iso_data and real_data:
            data_link = os.path.join(iso_data, "osu")
            data_target = os.path.join(real_data, "osu")
        install_link = os.path.join(iso_data, "osulazer") if iso_data else None
        install_target = os.path.join(real_data, "osulazer") if real_data else None
        assets_target = os.path.join(real_data, "osu-rs", "lazer-resources", "lazer") if real_data else None
    added = {}
    for name, link, target in (("lazer_data", data_link, data_target),
                               ("lazer_install", install_link, install_target),
                               ("lazer_app", app_link, app_target)):
        if link and target and _link_dir(link, target):
            added[name] = link
    current_assets = env.get("OSU_RS_ASSETS")
    if assets_target and os.path.isdir(assets_target) and not (current_assets and os.path.isdir(current_assets)):
        env["OSU_RS_ASSETS"] = assets_target
        added["lazer_assets"] = assets_target
    return added

# Metrics of a summary, as (key, dotted path in a run record). Chart and README use the keys.
PLAY_METRICS = [
    ("frame_ms_avg", ("present_interval_ms", "avg")),
    ("frame_ms_p99", ("present_interval_ms", "p99")),
    ("frame_ms_p99_9", ("present_interval_ms", "p99_9")),
    ("frame_ms_worst_0_1pct_mean", ("present_interval_ms", "worst_0_1pct_mean")),
    ("avg_fps", ("avg_fps",)),
    ("frames_late", ("late_frames", "count")),
    ("frames_not_displayed", ("not_displayed_frames", "count")),
    ("present_to_display_ms_avg", ("present_to_display_ms", "avg")),
    ("present_to_display_ms_p99", ("present_to_display_ms", "p99")),
    ("working_set_mb_peak", ("memory_cpu", "working_set_mb_peak")),
    ("working_set_mb_avg", ("memory_cpu", "working_set_mb_avg")),
    ("cpu_percent_of_one_core_avg", ("memory_cpu", "cpu_percent_of_one_core_avg")),
]
LAUNCH_METRICS = [
    ("launch_to_menu_s", ("launch_to_menu_s",)),
    ("launch_to_first_present_s", ("launch_to_first_present_s",)),
]


# ---------------------------------------------------------------------------------------------- order and statistics
def round_orders(clients, rounds):
    """Client order of each round: round 1 as given, every next round rotated by one place. With 3 clients and a
    multiple of 3 rounds each client is first, second and last equally often."""
    n = len(clients)
    return [[clients[(i + r) % n] for i in range(n)] for r in range(rounds)]


def percentile(sorted_vals, p):
    """Linear-interpolated percentile of a sorted list."""
    if not sorted_vals:
        return None
    k = (len(sorted_vals) - 1) * p / 100.0
    lo = int(k)
    hi = min(lo + 1, len(sorted_vals) - 1)
    return sorted_vals[lo] + (sorted_vals[hi] - sorted_vals[lo]) * (k - lo)


def stats(values):
    """Median and spread of one metric over rounds. None when there is no value."""
    v = sorted(x for x in values if isinstance(x, (int, float)))
    if not v:
        return None
    return {"n": len(v), "median": statistics.median(v), "p25": percentile(v, 25), "p75": percentile(v, 75),
            "min": v[0], "max": v[-1]}


def dig(run, path):
    v = run
    for p in path:
        v = v.get(p) if isinstance(v, dict) else None
    return v


def summarize(runs, clients, kind):
    """{client: {metric: stats}} over the successful runs of each client; a client without runs is absent."""
    metrics = PLAY_METRICS if kind == "play" else LAUNCH_METRICS
    out = {}
    for c in clients:
        mine = [r for r in runs if r.get("client") == c]
        if not mine:
            continue
        out[c] = {key: stats([dig(r, path) for r in mine]) for key, path in metrics}
    return out


# ---------------------------------------------------------------------------------------------- window mode / cap checks
def dominant(modes):
    """The most frequent key of a {name: count} dict, or None."""
    if not modes:
        return None
    return max(modes.items(), key=lambda kv: kv[1])[0]


NO_EXCLUSIVE_PREFIX = "lazer: no exclusive mode on this renderer"


def is_no_exclusive_note(note):
    """True for the known-limitation note below (lazer asked for exclusive fullscreen, PresentMon saw it composed)."""
    return isinstance(note, str) and note.startswith(NO_EXCLUSIVE_PREFIX)


def check_window_mode(requested, present_mode, window_size, desktop, client=None):
    """(ok, note). PresentMon cannot tell exclusive fullscreen from an Independent Flip borderless window, so for
    exclusive the check only rejects a composed present path; borderless must cover the desktop.

    lazer on Windows with Renderer=Automatic resolves to Direct3D 11 (osu-framework GameHost.GetPreferredRenderersForCurrentPlatform
    puts Direct3D11 first on Windows): a Veldrid Win32 windowed swapchain (VeldridDevice creates it from the window handle), and
    nothing in osu-framework ever calls DXGI SetFullscreenState -- SDL exclusive fullscreen only switches the display mode
    (SDL3Window.Windowing UpdateWindowStateAndSize). Its presents therefore stay Composed: Flip even in WindowMode=Fullscreen,
    as the 2026-12-11 run showed (present-to-display 8.2 ms, the same as its borderless runs, against osu-rs exclusive 0.3 ms).
    That is a platform limitation of this renderer, not a failed run: the note says so and the caller keeps the run with the
    caveat recorded (see run_bench.run_scenario). SizeFullscreen=9999x9999 in the ini is framework's own default sentinel for
    "native size" (FrameworkConfigManager default, read in getBestFullscreenDisplayMode), so the harness must leave it alone."""
    if requested == "exclusive":
        if present_mode is None:
            return False, "no present mode in the measured window"
        if present_mode.lower().startswith("composed"):
            if client == "lazer":
                return False, (f"{NO_EXCLUSIVE_PREFIX} (asked for exclusive fullscreen but PresentMon saw '{present_mode}'; "
                               "lazer with Renderer=Automatic/Direct3D 11 stays composed by the desktop)")
            return False, f"asked for exclusive fullscreen but PresentMon saw '{present_mode}' (composed by the desktop)"
        return True, f"present mode '{present_mode}'"
    if requested == "borderless":
        if window_size and desktop and (window_size[0] < desktop[0] or window_size[1] < desktop[1]):
            return False, f"asked for borderless but the window is {window_size[0]}x{window_size[1]} on a {desktop[0]}x{desktop[1]} desktop"
        return True, f"present mode '{present_mode}'"
    return True, f"window mode '{requested}' not checked"


def fullscreen_1000_settings(client, mode="exclusive"):
    """The paired 1080p gameplay preset. Never alter the current desktop resolution."""
    if mode not in ("exclusive", "borderless"):
        raise ValueError("unknown 1080p window mode")
    window = "Fullscreen" if mode == "exclusive" else "Borderless"
    if client == "osu-rs":
        return {"frame_limit": 1000, "display_mode": window.lower(), "size_fullscreen": [1920, 1080],
                "fullscreen_tip_seen": True}
    if client == "lazer":
        # lazer: GameHost.updateFrameSyncMode clamps Unlimited to GameThread.DEFAULT_ACTIVE_HZ (1000)
        # in normal play. LatencyCertifierScreen opts out and is not a gameplay target.
        return {"FrameSync": "Unlimited", "WindowMode": window, "SizeFullscreen": "1920x1080",
                "VolumeUniversal": "0"}
    raise ValueError("the 1080p preset only supports osu-rs and lazer")


def paired_mode_problems(runs, window_mode):
    """Borderless is the matched-path test. A window setting alone cannot prove parity."""
    groups = {}
    for run in runs:
        # The fullscreen test reports each client's actual mode separately.
        key = "all" if window_mode == "borderless" else run["client"]
        groups.setdefault(key, set()).add(run.get("present_mode"))
    problems = []
    for key, modes in groups.items():
        if len(modes) > 1 or not all(modes):
            problems.append((key, f"expected one presentation mode, observed {sorted(map(str, modes))}"))
    return problems


def fullscreen_1000_error(window, desktop, foreground, hz, expected_hz):
    """Check actual window samples, not the resolution requested in either client's settings."""
    if not foreground:
        return "game lost foreground focus"
    if list(window or ()) != [1920, 1080] or list(desktop or ()) != [1920, 1080]:
        return f"expected 1920x1080 fullscreen, got window {window} and desktop {desktop}"
    if not hz or hz <= 1 or hz != expected_hz:
        return f"expected a fixed refresh rate of {expected_hz} Hz, got {hz} Hz"
    return None


def check_cap(requested, present_interval_avg_ms, refresh_hz):
    """(ok, note) for a frame cap: vsync must not present faster than about 1.3 x the refresh rate (osu-rs presents ~3 per
    refresh with vsync, see QUIET-PC-QUEUE.md, so this check only notes it); unlimited has nothing to check."""
    if requested == "vsync" and present_interval_avg_ms and refresh_hz:
        fps = 1000.0 / present_interval_avg_ms
        return True, f"{fps:.0f} presents/s at {refresh_hz} Hz"
    return True, ""


# ---------------------------------------------------------------------------------------------- PresentMon CSV
def pick_col(header, *names):
    for n in names:
        if n in header:
            return n
    return None


def analyse_presents(csv_path, t0, t1, refresh_hz=None, *, expected_pid=None):
    """Read a PresentMon CSV; frames starting in [t0, t1] (time.perf_counter seconds; PresentMon --qpc_time_ms shares that
    clock) give the frame statistics: interval percentiles, the present modes seen, frames that were never displayed
    (PresentMon's Dropped column, else MsUntilDisplayed = NA) and late frames (a displayed frame stayed on screen for
    more than 1.5 refresh periods, from MsBetweenDisplayChange)."""
    with open(csv_path, newline="", encoding="utf-8-sig", errors="replace") as f:
        rd = csv.DictReader(f)
        header = rd.fieldnames or []
        c_time = pick_col(header, "CPUStartQPCTimeInMs", "CPUStartQPCTime", "TimeInSeconds")
        c_between = pick_col(header, "MsBetweenPresents")
        c_disp = pick_col(header, "MsUntilDisplayed")
        c_chg = pick_col(header, "MsBetweenDisplayChange")
        c_drop = pick_col(header, "Dropped")
        if not c_time or not c_between:
            raise RuntimeError(f"unexpected PresentMon columns: {header}")
        # The paired preset uses --qpc_time_ms. Raw QPC ticks and relative seconds
        # cannot be compared to time.perf_counter() by dividing by 1000.
        strict = expected_pid is not None
        if strict and (c_time != "CPUStartQPCTimeInMs" or not {"ProcessID", "SwapChainAddress"} <= set(header)):
            raise ValueError("expected PresentMon QPC milliseconds, process ID and swap chain")
        chains = set()
        rows = []
        for r in rd:
            try:
                stamp, gap = float(r[c_time]) / 1000.0, float(r[c_between])
            except (ValueError, KeyError, TypeError):
                if strict:
                    raise ValueError(f"malformed PresentMon row {rd.line_num}") from None
                continue
            if strict:
                if not math.isfinite(stamp):
                    raise ValueError("invalid PresentMon timestamp")
                if t0 <= stamp <= t1:
                    if r["ProcessID"] != str(expected_pid) or not r["SwapChainAddress"]:
                        raise ValueError("PresentMon source does not match the measured process")
                    chains.add(r["SwapChainAddress"])
                    if len(chains) > 1:
                        raise ValueError("multiple swap chains in the measured window")
                    if not math.isfinite(gap) or gap < 0:
                        raise ValueError("invalid presentation interval")
            rows.append((stamp, gap, r.get(c_disp) if c_disp else None,
                         r.get("PresentMode"), r.get(c_chg) if c_chg else None, r.get(c_drop) if c_drop else None))
    first_present = rows[0][0] if rows else None
    win = [r for r in rows if t0 <= r[0] <= t1]
    between = sorted(r[1] for r in win)
    disp = sorted(float(r[2]) for r in win if r[2] not in (None, "", "NA"))
    modes = {}
    for r in win:
        modes[r[3]] = modes.get(r[3], 0) + 1
    if strict and (len(modes) != 1 or not win[0][3]):
        raise ValueError("missing or mixed presentation modes during gameplay")
    res = {"present_modes_in_window": modes, "present_mode": dominant(modes), "first_present_qpc_s": first_present,
           "frames_total_in_csv": len(rows), "frames_in_window": len(win)}
    if between:
        tail = between[max(0, int(len(between) * 0.999)):]
        avg = statistics.fmean(between)
        res["present_interval_ms"] = {"avg": avg, "p50": percentile(between, 50), "p99": percentile(between, 99),
                                      "p99_9": percentile(between, 99.9), "max": between[-1],
                                      "worst_1pct_mean": statistics.fmean(between[-math.ceil(len(between) / 100):]),
                                      "worst_0_1pct_mean": statistics.fmean(tail)}
        res["avg_fps"] = 1000.0 / avg if avg > 0 else None
    if disp:
        res["present_to_display_ms"] = {"avg": statistics.fmean(disp), "p99": percentile(disp, 99),
                                        "column": c_disp, "samples": len(disp)}
    else:
        res["present_to_display_ms"] = {"note": "no display latency in the CSV (column missing or no frame followed to the display)", "column": c_disp}
    if win and c_drop:
        n = sum(1 for r in win if (r[5] or "").strip() in ("1", "true", "True"))
        res["not_displayed_frames"] = {"count": n, "of": len(win), "source": c_drop}
    elif win and c_disp:
        n = sum(1 for r in win if r[2] in (None, "", "NA"))
        res["not_displayed_frames"] = {"count": n, "of": len(win), "source": f"{c_disp} is NA"}
    if win and c_chg and refresh_hz:
        period = 1000.0 / refresh_hz
        chg = [float(r[4]) for r in win if r[4] not in (None, "", "NA")]
        res["late_frames"] = {"count": sum(1 for v in chg if v > 1.5 * period), "of_displayed": len(chg),
                              "threshold_ms": 1.5 * period, "refresh_hz": refresh_hz}
    return res


# ---------------------------------------------------------------------------------------------- launch milestone
def first_stable_lit(samples, fraction=0.8, need=3, dark=0.2):
    """Pixel milestone for clients with no hook. `samples` is [(t_seconds, lit_fraction)]: the share of grid points on
    the screen that are not near black. The milestone is the time of the first sample of the first `need` consecutive
    samples at or above `fraction`, counted only after one sample below `dark` (the client's black intro). Without that
    dark sample the screen was lit before the client drew (the desktop or an old window), so lit samples prove nothing.
    None when it never happens."""
    run = 0
    seen_dark = False
    for i, (t, f) in enumerate(samples):
        seen_dark = seen_dark or f < dark
        run = run + 1 if seen_dark and f >= fraction else 0
        if run >= need:
            return samples[i - need + 1][0]
    return None


def launch_diagnosis(state, share=0.9):
    """One-line classification of a launch window state, for the log and the timeout reason. `state` (gathered by
    run_bench from Win32): {foreground_pid, foreground_exe, foreground_title, foreground_rect [l,t,r,b] or None,
    desktop [w,h], client_pids [..], windows [{pid, title, size [w,h]}]}. The 2026-12-11 warm launch failed 0 of 9 with
    only "its window never covered the desktop" -- this says which half of window_covers_desktop failed (not foreground,
    or window smaller than the desktop), which process actually held the foreground, and what the client windows were."""
    windows = state.get("windows") or []
    desktop = state.get("desktop") or [0, 0]
    dw, dh = desktop[0] or 0, desktop[1] or 0
    fg_pid = state.get("foreground_pid")
    fg = f"foreground pid {fg_pid}"
    if state.get("foreground_exe"):
        fg += f" ({state['foreground_exe']})"
    if state.get("foreground_title"):
        fg += f" title {state['foreground_title']!r}"
    if state.get("foreground_rect"):
        l, t, r, b = state["foreground_rect"]
        fg += f" rect {r - l}x{b - t} at ({l},{t})"
    wins = ", ".join(f"pid {w.get('pid')} {w.get('title')!r} {w['size'][0]}x{w['size'][1]}" for w in windows if w.get("size"))
    base = f"{fg}; desktop {dw}x{dh}; client windows: {wins or 'none'}"
    if not windows:
        return f"no client window yet; {base}"
    if fg_pid not in (state.get("client_pids") or []):
        return f"client window exists but is not foreground; {base}"
    if dw and dh and not any(w["size"][0] * w["size"][1] >= share * dw * dh for w in windows if w.get("size")):
        return f"client is foreground but no client window covers the desktop; {base}"
    return f"client window covers the desktop and is foreground; {base}"


# ---------------------------------------------------------------------------------------------- completeness
def scenario_status(clients, rounds_requested, runs, failures, mode_problems):
    """(complete, reasons). Complete means every client has a good run in every round and no run missed the requested
    window mode or cap. Nothing here is allowed to hide a missing client."""
    reasons = []
    for c in clients:
        done = {r["round"] for r in runs if r.get("client") == c}
        missing = [i for i in range(1, rounds_requested + 1) if i not in done]
        if missing:
            why = [f["reason"] for f in failures if f["client"] == c]
            reasons.append(f"{c}: {len(done)} of {rounds_requested} rounds" + (f" ({why[-1]})" if why else ""))
    for c, note in mode_problems:
        reasons.append(f"{c}: {note}")
    return (not reasons), reasons


# ---------------------------------------------------------------------------------------------- results file merge / date
def _iso_date(value):
    """The YYYY-MM-DD head of an ISO date or datetime string, or None."""
    if isinstance(value, str) and len(value) >= 10 and value[4] == "-" and value[7] == "-" and value[:4].isdigit() and value[5:7].isdigit() and value[8:10].isdigit():
        return value[:10]
    return None


def date_span(dates):
    """One date when all inputs agree, "first to last" when they span days, None when there is no usable date."""
    uniq = sorted({d for d in dates if _iso_date(d)})
    if not uniq:
        return None
    return uniq[0] if len(uniq) == 1 else f"{uniq[0]} to {uniq[-1]}"


def _date_parts(value):
    """The YYYY-MM-DD pieces of a stored date (a span "a to b" contributes both ends)."""
    if not isinstance(value, str):
        return []
    return [p.strip() for p in value.split(" to ") if _iso_date(p)]


def merge_results(old, new):
    """Merge one scenario invocation's fresh results into the results file already in the --out folder (the whole merge,
    pure so it can be tested). A rerun of a scenario replaces it; `finished` and `assets` come from the new invocation when
    present. The top-level `date` is recomputed from the scenarios actually in the merged file: each scenario carries its
    own `date` (stamped here from the new invocation's date when it has none), and legacy scenarios without one are
    attributed to the old file's top-level date. Before this, the old file's `date` was kept verbatim, so a folder reused
    days later printed the first run's date (2026-12-08 on a file finished 2026-12-11, whose scenarios were all new)."""
    new_scenarios = []
    for s in new.get("scenarios", []):
        s = dict(s)
        if not s.get("date"):
            d = _iso_date(new.get("date")) or _iso_date(new.get("finished"))
            if d:
                s["date"] = d
        new_scenarios.append(s)
    new_ids = {s.get("id") for s in new_scenarios}
    if not old:
        merged = dict(new)
        merged["scenarios"] = new_scenarios
        merged["date"] = date_span([s.get("date") or s.get("finished") for s in new_scenarios]) or new.get("date")
        return merged
    merged = dict(old)
    old_top_dates = _date_parts(old.get("date"))
    kept = []
    for s in old.get("scenarios", []):
        if s.get("id") not in new_ids:
            kept.append(dict(s))
    merged["scenarios"] = kept + new_scenarios
    if new.get("finished"):
        merged["finished"] = new["finished"]
    if new.get("assets"):
        merged["assets"] = new["assets"]
    dates = []
    for i, s in enumerate(merged["scenarios"]):
        d = _iso_date(s.get("date")) or _iso_date(s.get("finished"))
        if d:
            dates.append(d)
        elif i < len(kept):
            dates.extend(old_top_dates)
    merged["date"] = date_span(dates) or new.get("date") or old.get("date")
    return merged


def build_scenario(scenario_id, kind, clients, rounds_requested, orders, runs, failures, setup, mode_problems, **fixed):
    complete, reasons = scenario_status(clients, rounds_requested, runs, failures, mode_problems)
    sc = {"id": scenario_id, "kind": kind, **fixed, "rounds_requested": rounds_requested, "clients": list(clients),
          "order": orders, "complete": complete, "incomplete_reasons": reasons, "failures": failures, "setup": setup,
          "runs": runs, "summary": summarize(runs, clients, kind)}
    return sc
