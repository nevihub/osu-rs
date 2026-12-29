"""Pure parts of the Linux and macOS benchmarks (no processes, no /proc, no display): command/env/settings builders,
stdout-marker and diagnostics-JSON parsing, /proc text parsing, statistics, and completeness checks.
`desktop_bench.py` drives the game. The platform tests use synthetic input.

The numbers come from the game's own diagnostics file (`OSU_RS_DIAG_DIR`, see crates/osu-app/src/diag.rs):
the play's `frame_interval` histogram is the time between frame starts inside the app, not a presented or
displayed interval. The harness validates each run against what was
requested (backend, display mode, map) and fails the run loudly on any mismatch.
"""
import math
import re
import statistics
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import bench_core as shared  # noqa: E402
from diag_metrics import SUMMARY_METRICS, numeric, play_metrics, stats, summarize_runs

# ---------------------------------------------------------------------------------------------- request -> game inputs
DISPLAY_MODES = ("windowed", "borderless", "fullscreen")
BACKENDS = ("auto", "vulkan")  # dx12 is Windows-only in wgpu; the game's --backend accepts auto|dx12|vulkan|any


def check_request(req):
    """Errors in a request dict {session, backend, display_mode, frame_limit, size, map_words, pick, seconds}.
    Empty list = runnable. Pure, so the same refusal happens in --dry-run and in tests."""
    errs = []
    mac = req.get("session") == "cocoa"
    if not mac and req.get("session") not in ("auto", "wayland", "x11"):
        errs.append(f"--session: expected auto, wayland or x11, got {req.get('session')!r}")
    if mac and req.get("backend") != "metal":
        errs.append("macOS runs require Metal")
    if not mac and req.get("backend") not in BACKENDS:
        errs.append(f"--backend: expected auto or vulkan on Linux, got {req.get('backend')!r}")
    if req.get("display_mode") not in DISPLAY_MODES:
        errs.append(f"--display-mode: expected {'|'.join(DISPLAY_MODES)}, got {req.get('display_mode')!r}")
    fl = req.get("frame_limit")
    if fl not in ("unlimited", "vsync") and not (isinstance(fl, int) and 30 <= fl <= 10000):
        errs.append(f"--frame-limit: expected unlimited, vsync or 30..10000, got {fl!r}")
    for key, mode in (("size", "windowed"), ("fullscreen_size", "fullscreen")):
        if req.get(key) is None:
            continue
        flag = "--" + key.replace("_", "-")
        size = re.fullmatch(r"([0-9]{1,5})x([0-9]{1,5})", req[key])
        if not size or int(size[1]) < 640 or int(size[2]) < 480:
            errs.append(f"{flag} requires a WxH of at least 640x480")
        if req.get("display_mode") != mode:
            errs.append(f"{flag} only applies with --display-mode {mode}")
    words = str(req.get("map_words") or "").split()
    if req.get("osz") and words:
        errs.append("--osz and --map-words are mutually exclusive")
    if not req.get("osz") and (not words or any(w.startswith("--") for w in words)):
        errs.append("--map-words needs search terms without command-line options")
    if req.get("start_at_ms") is not None and not math.isfinite(req["start_at_ms"]):
        errs.append("--start-at must be a finite time")
    if req.get("map_md5") and not re.fullmatch("[a-fA-F0-9]{32}", req["map_md5"]):
        errs.append("--map-md5 must be 32 hexadecimal characters")
    if not isinstance(req.get("pick"), int) or req["pick"] < 1:
        errs.append("--pick counts from 1")
    if not (isinstance(req.get("seconds"), (int, float)) and math.isfinite(req["seconds"]) and req["seconds"] >= 5):
        errs.append("--seconds is the measured play length after attach; give at least 5")
    if req.get("pure"):
        if req.get("pick") != 1:
            errs.append("osu-pure supports only --pick 1")
        if req.get("display_mode") != "windowed":
            errs.append("osu-pure only supports --display-mode windowed with --exit-after (Pure rejects --display)")
        if req.get("start_at_ms") is not None:
            errs.append("--start-at is unavailable in osu-pure")
        fl = req.get("frame_limit")
        if fl not in ("unlimited", "vsync", 1000):
            errs.append("osu-pure only supports 1000 fps, unlimited or vsync in this bench")
    return errs


def build_settings(req):
    """The temp settings file for one run (schema 2, the keys osu-app reads; see Settings::from_json).
    Volumes are irrelevant under --mute but pinned anyway so nothing depends on the user's file."""
    out = {"schema": 2, "display_mode": req["display_mode"], "frame_limit": req["frame_limit"],
           "skin": req.get("skin") or "argon",
           "volume_master": 0.2, "volume_music": 0.28, "volume_hitsound": 1.0, "volume_sample": 1.0,
           "check_for_updates": False, "fullscreen_tip_seen": True}
    if req.get("size"):
        w, h = req["size"].split("x")
        out["windowed_size"] = [int(w), int(h)]
    if req["display_mode"] == "fullscreen" and req.get("fullscreen_size"):
        w, h = req["fullscreen_size"].split("x")
        out["size_fullscreen"] = [int(w), int(h)]
    return out


def build_command(req, exe):
    """The muted autoplay command. --display is always passed for Practice: --exit-after alone forces a windowed
    window (crates/osu-app/src/game.rs `resumed`), so without it borderless/fullscreen would silently not happen.
    Pure rejects --pick/--skin/--display/--backend/--size; its window mode, size and skin come from settings, and
    --benchmark-uncapped lifts its saved limiter for an unlimited request."""
    pure = shared.is_pure_binary(exe) or bool(req.get("pure"))
    cmd = [exe]
    cmd += ["--osz", req["osz"]] if req.get("osz") else req["map_words"].split()
    if pure:
        if req.get("frame_limit") == "unlimited":
            cmd.append("--benchmark-uncapped")
        cmd += ["--auto", "--mute"]
    else:
        cmd += ["--pick", str(req["pick"]), "--auto", "--mute", "--skin", req.get("skin") or "argon",
                "--display", req["display_mode"]]
    cmd += ["--exit-after", str(req["seconds"])]
    # The game accepts Metal via WGPU_BACKEND, not as a CLI preference.
    if not pure:
        if req["backend"] not in ("auto", "metal"):
            cmd += ["--backend", req["backend"]]
        if req.get("size"):
            cmd += ["--size", req["size"]]
    # Pure rejects --start-at at startup; keeping it makes an unsupported request fail loudly, not silently.
    if req.get("start_at_ms") is not None:
        cmd += ["--start-at", str(req["start_at_ms"])]
    if req.get("mods"):
        cmd += ["--mods", req["mods"]]
    return cmd


def build_env(req, base, diag_dir, settings_path):
    """Session/backend environment for the child. Returns (env, errors): a Wayland run without
    WAYLAND_DISPLAY (and an X11 run without DISPLAY) is an error, never a silent fallback.

    App-data roots (HOME/XDG/APPDATA/LOCALAPPDATA) are always redirected into a run-private tree:
    Pure ignores OSU_RS_SETTINGS and reads/writes its profile from app_data_dir(), so a temp settings
    file alone would still expose the player's real profile."""
    env = dict(base)
    # Drop inherited private/renderer overrides for every run (the backend is selected below); this also
    # prevents a shell OSU_RENDER_BACKENDS from overriding WGPU_BACKEND or an inherited OSU_RS_* path from
    # pointing the child at the player's real data.
    shared.strip_private_env(env)
    platform = "macos" if req.get("session") == "cocoa" else "linux"
    overrides, _ = shared.isolated_app_data_env(Path(settings_path).parent, platform=platform)
    env.update(overrides)
    home = Path(overrides["HOME"])
    if req.get("osz"):
        env.update(OSU_RS_SONGS=str(home / "songs"), OSU_RS_STABLE_SONGS="", OSU_RS_NO_LAZER="1",
                   OSU_RS_ASSETS=req["assets"])
    env["OSU_RS_SETTINGS"] = settings_path
    env["OSU_RS_DIAG_DIR"] = diag_dir
    if req.get("gpu_timing"):
        env["OSU_RS_GPU_TIMING"] = "1"
    else:
        env.pop("OSU_RS_GPU_TIMING", None)
    errs = []
    # winit 0.30 probes the Wayland socket first and ignores WINIT_UNIX_BACKEND.
    # Popen closes inherited file descriptors so a WAYLAND_SOCKET fd would be stale.
    env.pop("WINIT_UNIX_BACKEND", None)
    env.pop("WAYLAND_SOCKET", None)
    session = req["session"]
    if session == "wayland":
        env.pop("DISPLAY", None)
        if not env.get("WAYLAND_DISPLAY"):
            errs.append("Wayland requested but WAYLAND_DISPLAY is not set in this shell; "
                        "run inside a Wayland session or use --session auto/x11")
    elif session == "x11":
        env.pop("WAYLAND_DISPLAY", None)
        if not env.get("DISPLAY"):
            errs.append("X11 requested but DISPLAY is not set in this shell; "
                        "run inside an X session or use --session auto/wayland")
    if req["backend"] != "auto":
        env["WGPU_BACKEND"] = req["backend"]
    else:
        env.pop("WGPU_BACKEND", None)
    return env, errs


# ---------------------------------------------------------------------------------------------- stdout markers
RX_ADAPTER = re.compile(r"adapter: (.*) \((\w+)\), present mode: (\S+?), frame latency: (\d+)")
RX_FIRST_RUN = re.compile(r"timing: first gameplay frame at (\d+(?:\.\d+)?) ms of the run")
RX_FIRST_PICK = re.compile(r"timing: first gameplay frame ([\d.]+) ms after the menu pick \(at (\d+(?:\.\d+)?) ms of the run\)")
RX_FIRST_MENU = re.compile(r"startup: first menu frame (\d+(?:\.\d+)?) ms")
RX_INTERACTIVE = re.compile(r"startup: interactive main menu (\d+(?:\.\d+)?) ms")
RX_AUDIO_UNDERRUNS = re.compile(r"audio: underruns (\d+) \(source: ([^)]*)\)")
RX_AUDIO_CALLBACKS = re.compile(r"audio: callbacks (\d+), max callback gap ([\d.]+) ms")
RX_FRAME_TIME = re.compile(r"frame time: average ([\d.]+) ms \(([\d.]+) fps\), worst ([\d.]+) ms")
RX_CLOCK = re.compile(r"clock at exit: (-?\d+(?:\.\d+)?) ms \(rate (\d+(?:\.\d+)?)x, lead-in start (-?\d+) ms\)")


def parse_stdout(text):
    """Marker lines of one run's stdout. Values are the game's own (ms after process start), kept as text
    fields plus floats; the first occurrence of each marker wins."""
    out = {}
    if "falling back to borderless" in text:
        out["fell_back_to_borderless"] = True
    for line in text.splitlines():
        if line.startswith("exit reason: "):
            out["exit_reason"] = line[len("exit reason: "):]
        m = RX_ADAPTER.search(line)
        if m and "adapter" not in out:
            out["adapter"] = {"name": m.group(1), "backend": m.group(2), "present_mode": m.group(3),
                              "frame_latency": int(m.group(4))}
        for key, rx in (("clock", RX_CLOCK), ("first_gameplay_ms", RX_FIRST_RUN), ("first_pick_ms", RX_FIRST_PICK),
                        ("first_menu_frame_ms", RX_FIRST_MENU), ("interactive_ms", RX_INTERACTIVE)):
            m = rx.search(line)
            if m and key not in out:
                out[key] = [float(g) for g in m.groups()]
        m = RX_AUDIO_UNDERRUNS.search(line)
        if m and "audio_underruns" not in out:
            out["audio_underruns"] = {"count": int(m.group(1)), "source": m.group(2)}
        m = RX_AUDIO_CALLBACKS.search(line)
        if m and "audio_callbacks" not in out:
            out["audio_callbacks"] = {"count": int(m.group(1)), "max_callback_gap_ms": float(m.group(2))}
        m = RX_FRAME_TIME.search(line)
        if m and "frame_time" not in out:
            out["frame_time"] = {"avg_ms": float(m.group(1)), "fps": float(m.group(2)), "worst_ms": float(m.group(3))}
    return out


# ---------------------------------------------------------------------------------------------- diagnostics JSON
def newest_diag(paths):
    """The run file of this process: names sort by time (run-YYYYMMDD-HHMMSS.json), so the newest name wins."""
    runs = [p for p in paths if re.search(r"(^|/)run-\d{8}-\d{6}\.json$", p)]
    return sorted(runs)[-1] if runs else None


def validate_run(metrics, markers, req):
    """Why this run does not count, or None. Checked against what was requested, from the game's own records:
    the diagnostics gfx backend and settings labels, and the map the diag says it played. A mismatch is a
    failed run (the scenario is then incomplete), never a silently kept number."""
    if not metrics:
        return "no usable diagnostics play"
    for field in ("settings", "window", "audio", "memory_mb"):
        if metrics.get(field) is not None and not isinstance(metrics[field], dict):
            return f"invalid {field} in diagnostics"
    if markers.get("fell_back_to_borderless") and req["display_mode"] == "fullscreen":
        return "display mode mismatch: the game fell back from fullscreen to borderless (see stdout)"
    if req["backend"] != "auto":
        got = str((metrics.get("gfx") or {}).get("backend") or "")
        if got.lower() != req["backend"].lower():
            return f"backend mismatch: requested {req['backend']}, the game ran {got or 'unknown'}"
        ad = (markers.get("adapter") or {}).get("backend")
        if ad and ad.lower() != req["backend"].lower():
            return f"backend mismatch: requested {req['backend']}, stdout adapter says {ad}"
    settings = metrics.get("settings") or {}
    want_display = {"windowed": "Windowed", "borderless": "Borderless", "fullscreen": "Fullscreen"}[req["display_mode"]]
    got_display = settings.get("display_mode")
    if got_display != want_display:
        return f"display mode mismatch: requested {want_display}, the game ran {got_display}"
    got_limit = settings.get("frame_limit")
    limit = req["frame_limit"]
    if req.get("pure"):
        # edition::constrain maps Pure's 1000 fps setting to Unlimited ("Basically unlimited", 1000 Hz ceiling);
        # smaller numeric caps become 2x refresh and are refused, while --frame-limit unlimited uses the bypass.
        if limit == "vsync":
            want = "VSync"
        elif limit in ("unlimited", 1000):
            want = "Basically unlimited"
        else:
            return f"frame limit mismatch: osu-pure cannot run {limit} fps (only 1000 or unlimited)"
    else:
        want = {"unlimited": "Unlimited", "vsync": "VSync"}.get(limit, f"{limit} fps")
    if got_limit != want:
        return f"frame limit mismatch: requested {want!r}, the game ran {got_limit!r}"
    beatmap = metrics.get("map")
    md5 = beatmap.get("md5", "") if isinstance(beatmap, dict) else ""
    if not isinstance(md5, str) or not re.fullmatch("[a-fA-F0-9]{32}", md5):
        return "missing beatmap MD5 in diagnostics"
    if req.get("map_md5") and md5.lower() != req["map_md5"].lower():
        return f"map mismatch: requested {req['map_md5']}, got {md5}"
    if markers.get("exit_reason") != "--exit-after":
        return f"play ended early or without its exit marker ({markers.get('exit_reason', 'unknown')})"
    if req.get("gpu_timing"):
        timing = metrics.get("gpu_time")
        if not isinstance(timing, dict) or not numeric(timing.get("p99_ms")):
            return "GPU timestamps requested but unavailable"
    wall = metrics.get("wall_ms")
    if not numeric(wall) or wall < req["seconds"] * 1000 - 100:
        return f"short or missing play duration: expected {req['seconds']} seconds, got {wall!r} ms"
    # A paused window still renders and exits on wall time. Allow startup and practice-entry
    # delays, but require the map clock to cover most of the requested run.
    if "clock" not in markers:
        return "missing gameplay clock at exit"
    end, rate, lead = markers["clock"]
    start = req.get("start_at_ms")
    elapsed = end - (lead if start is None else max(start, lead))
    if rate <= 0 or elapsed < req["seconds"] * 1000 * rate * 0.9:
        return f"insufficient gameplay clock progress: {elapsed:.1f} map ms at {rate}x in {req['seconds']} s"
    window = metrics.get("window") or {}
    if window.get("mode") and window["mode"] != want_display:
        return f"display mode mismatch: window reports {window['mode']}, expected {want_display}"
    size = req.get("size") or req.get("fullscreen_size")
    if size:
        actual = f"{window.get('width')}x{window.get('height')}"
        if actual != size:
            return f"window size mismatch: requested {size}, got {actual}"
    if req.get("session") == "cocoa":
        # Old macOS builds filled these with placeholder zeros.
        memory = metrics.get("memory_mb") or {}
        for name, value in (("CPU time", metrics.get("cpu_ms")), ("resident memory", memory.get("working_set_peak")),
                            ("physical footprint", memory.get("phys_footprint_peak"))):
            if not numeric(value) or value <= 0:
                return f"missing macOS {name} measurement"
    return None


def startup_ms(metrics, markers):
    """Process start to the first gameplay frame, preferring the game's own clock (ms of the run)."""
    for key in ("first_gameplay_ms", "first_pick_ms"):
        vals = markers.get(key)
        if vals:
            return vals[-1]  # at N ms of the run is the last group in both line shapes
    if metrics and metrics.get("load", {}).get("first_frame_ms") is not None:
        return float(metrics["load"]["first_frame_ms"])
    return None


# ---------------------------------------------------------------------------------------------- /proc text
def parse_statm(text, page_size=4096):
    """(rss_bytes, private_bytes) from /proc/<pid>/statm: total, resident, shared pages.
    Private is resident minus shared, the same estimate the game's own Linux sampler uses."""
    fields = text.split()
    if len(fields) < 3:
        return None
    try:
        resident = int(fields[1]) * page_size
        shared = int(fields[2]) * page_size
    except ValueError:
        return None
    return resident, max(0, resident - shared)


def parse_stat_cpu(text, ticks_per_sec=100):
    """utime+stime in ms from /proc/<pid>/stat. The comm field may contain spaces and ')', so the
    fields after the last ')' are counted from field 3 (utime is the 12th field after it)."""
    after = text.rsplit(")", 1)[-1].split()
    if len(after) < 13:
        return None
    try:
        utime, stime = int(after[11]), int(after[12])
    except ValueError:
        return None
    return (utime + stime) * 1000.0 / ticks_per_sec


def parse_io_read_bytes(text):
    """read_bytes from /proc/<pid>/io, or None."""
    for line in text.splitlines():
        k, sep, v = line.partition(":")
        if sep and k.strip() == "read_bytes":
            try:
                return int(v.strip())
            except ValueError:
                return None
    return None


def summarize_samples(samples):
    """samples: [(t_s, rss_bytes, cpu_ms)] from the external sampler. CPU % of one core over the sampled span."""
    if len(samples) < 2:
        return {"external_samples": len(samples), "note": "too few /proc samples"}
    wall = samples[-1][0] - samples[0][0]
    cpu = samples[-1][2] - samples[0][2]
    rss = [s[1] for s in samples]
    return {"external_samples": len(samples),
            "rss_mb_avg": statistics.fmean(rss) / 1048576.0,
            "rss_mb_peak": max(rss) / 1048576.0,
            "cpu_pct_one_core_avg": (cpu / wall / 10.0) if wall > 0 else None}  # cpu delta is ms, wall is s


# ---------------------------------------------------------------------------------------------- completeness
def scenario_status(runs_requested, runs, failures):
    """(complete, reasons). Complete means every requested run finished and validated. Nothing hides a gap:
    a missing, crashed or mismatched run is listed with its reason."""
    reasons = []
    done = {r.get("run") for r in runs}
    for i in range(1, runs_requested + 1):
        if i not in done:
            why = next((f.get("reason") for f in failures if f.get("run") == i), "not run")
            reasons.append(f"run {i}: missing ({why})")
    return (not reasons), reasons
