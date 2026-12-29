#!/usr/bin/env python3
"""Native muted autoplay benchmark for Linux and macOS. Python 3 standard library only.

A completed run must match the requested backend, display, frame limit and map.
Frame intervals and present returns measure the client, not display scanout.
Use --dry-run to see the command and settings without starting the game.
"""
import argparse
import datetime as dt
import hashlib
import json
import math
import os
import platform
import shlex
import subprocess
import sys
import tempfile
import threading
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bench_core as shared  # noqa: E402
import desktop_bench_core as core  # noqa: E402

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
DEFAULT_OSZ = os.path.join(REPO, "reference", "upstream", "osu", "osu.Game.Tests", "Resources", "Archives", "241526 Soleily - Renatus.osz")
DEFAULT_HARD_MD5 = "cb52bcebcc680909f0c81257e2222540"
DEFAULT_MAP_WORDS = "gaster blaster"  # same map as the Windows benchmark (tools/bench/README.md)


def log(msg):
    print(f"[osu-rs bench] {msg}", flush=True)


def sha256_of(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def resolve_out(out):
    """The output folder: a new temp folder by default, never inside the repo (run files hold game art paths
    and logs that do not belong in the checkout)."""
    out = os.path.realpath(out)
    if os.path.commonpath((out, os.path.realpath(REPO))) == os.path.realpath(REPO):
        raise SystemExit(f"--out must be outside the repo: {out}")
    if os.path.exists(out) and (not os.path.isdir(out) or os.listdir(out)):
        raise SystemExit(f"--out must be a new or empty directory: {out}")
    return out


class OutputReader:
    """Reads the game's stdout on a thread; keeps every line for stdout.txt and the marker times."""

    def __init__(self, stream):
        self.lines = []
        self.lock = threading.Lock()
        self.marks = {}  # line -> perf_counter of arrival
        self.thread = threading.Thread(target=self._read, args=(stream,), daemon=True)
        self.thread.start()

    def _read(self, stream):
        for line in stream:
            now = time.perf_counter()
            line = line.rstrip("\n")
            with self.lock:
                self.lines.append(line)
                for marker in ("timing: first gameplay frame", "startup: first menu frame",
                               "startup: interactive main menu", "adapter:", "audio: underruns",
                               "--- run summary ---"):
                    if marker in line and marker not in self.marks:
                        self.marks[marker] = now

    def text(self):
        with self.lock:
            return "\n".join(self.lines)


class ProcSampler:
    """External cross-check: RSS and process CPU time from /proc/<pid>, polled by the run loop (2 Hz, no
    thread of its own). The pid is the one process started; the game spawns no child processes, its
    workers are threads of the same pid."""

    def __init__(self, pid):
        self.pid = pid
        self.samples = []  # (t_perf, rss_bytes, cpu_ms)
        try:
            self.page_size = os.sysconf("SC_PAGE_SIZE")
            self.ticks = os.sysconf("SC_CLK_TCK")
        except (ValueError, OSError, AttributeError):
            self.page_size, self.ticks = 4096, 100

    def poll(self):
        try:
            with open(f"/proc/{self.pid}/statm") as f:
                mem = core.parse_statm(f.read(), self.page_size)
            with open(f"/proc/{self.pid}/stat") as f:
                cpu = core.parse_stat_cpu(f.read(), self.ticks)
        except OSError:
            return
        if mem and cpu is not None:
            self.samples.append((time.perf_counter(), mem[0], cpu))

    def summary(self):
        return core.summarize_samples(self.samples)


def stop_process(proc, grace=5.0):
    """Only signal the PID returned by this run's Popen."""
    if proc.poll() is not None:
        return "already exited"
    proc.terminate()
    try:
        proc.wait(timeout=grace)
        return "SIGTERM"
    except subprocess.TimeoutExpired:
        proc.kill()
        proc.wait(timeout=10)
        return "SIGKILL after SIGTERM timeout"


class RunFailure(Exception):
    pass


def run_one(req, exe, out_dir, index, startup_timeout):
    """One muted autoplay run. Returns the result dict; raises RunFailure with the reason it does not count."""
    run_dir = os.path.join(out_dir, f"run{index:02d}")
    diag_dir = os.path.join(run_dir, "diag")
    os.makedirs(diag_dir)
    settings_path = os.path.join(run_dir, "osu-rs-settings.json")
    cmd = core.build_command(req, os.path.abspath(exe))
    base_env = os.environ.copy()
    env, errs = core.build_env(req, base_env, diag_dir, settings_path)
    if errs:
        raise RunFailure("; ".join(errs))
    # Seed OSU_RS_SETTINGS and both editions' actual settings files inside the isolated app-data tree:
    # Pure ignores OSU_RS_SETTINGS and reads app_data_dir()/settings.json instead.
    platform = "macos" if req["session"] == "cocoa" else "linux"
    shared.preserve_lazer_readonly(env, base_env, platform=platform)
    shared.write_benchmark_settings(settings_path, core.build_settings(req), env, platform=platform)
    if req.get("osz"):
        os.makedirs(env["HOME"], exist_ok=True)
    res = {"run": index, "cmd": cmd[1:], "settings": "temp settings file "
             f"({req['display_mode']}, limit {req['frame_limit']}) in isolated appdata; the user's settings.json is untouched"}
    log(f"run {index}: {shlex.join(cmd)}")
    t_spawn = time.perf_counter()
    cwd = env["HOME"] if req.get("osz") else os.path.dirname(cmd[0])
    proc = subprocess.Popen(cmd, cwd=cwd, env=env, stdout=subprocess.PIPE,
                            stderr=subprocess.STDOUT, text=True, errors="replace", bufsize=1)
    reader = OutputReader(proc.stdout)
    sampler = None if req["session"] == "cocoa" else ProcSampler(proc.pid)
    res["pid"] = proc.pid
    deadline = t_spawn + startup_timeout
    first_frame_at = None
    ended = None
    try:
        while time.perf_counter() < deadline:
            code = proc.poll()
            if sampler is not None:
                sampler.poll()
            if first_frame_at is None and "timing: first gameplay frame" in reader.marks:
                first_frame_at = reader.marks["timing: first gameplay frame"]
                deadline = first_frame_at + req["seconds"] + 15
            if code is not None:
                ended = f"exited {code}"
                break
            time.sleep(0.5)
        else:
            ended = stop_process(proc)
            raise RunFailure(f"the game did not exit within {deadline - t_spawn:.0f} s ({ended}); "
                             f"last stdout lines:\n" + "\n".join(reader.text().splitlines()[-5:]))
    finally:
        if proc.poll() is None:
            ended = stop_process(proc)
        reader.thread.join(timeout=2)
        proc.stdout.close()
        with open(os.path.join(run_dir, "stdout.txt"), "w", encoding="utf-8") as f:
            f.write(reader.text() + "\n")
    res["ended"] = ended
    if sampler is not None:
        res["external"] = sampler.summary()
    if proc.returncode not in (0, None):
        raise RunFailure(f"osu-app exited with code {proc.returncode} (see stdout.txt in {run_dir})")
    markers = core.parse_stdout(reader.text())
    if first_frame_at is not None:
        markers["_harness_first_gameplay_s"] = first_frame_at - t_spawn
    diag_path = core.newest_diag([os.path.join(diag_dir, n) for n in os.listdir(diag_dir)]) if os.path.isdir(diag_dir) else None
    if not diag_path:
        raise RunFailure(f"no diagnostics run file in {diag_dir} (OSU_RS_DIAG_DIR); the game wrote none")
    res["diag_file"] = os.path.basename(diag_path)
    with open(diag_path, encoding="utf-8") as f:
        diag = json.load(f)
    metrics, why = core.play_metrics(diag)
    if why:
        raise RunFailure(why)
    problem = core.validate_run(metrics, markers, req)
    if problem:
        raise RunFailure(problem)
    metrics["startup_ms"] = core.startup_ms(metrics, markers)
    if markers.get("_harness_first_gameplay_s") is not None:
        metrics["startup_harness_ms"] = markers["_harness_first_gameplay_s"] * 1000.0
    urg = (markers.get("audio_underruns") or {}).get("count")
    diag_urg = (metrics.get("audio") or {}).get("underruns")
    if urg is not None and diag_urg is not None and urg != diag_urg:
        log(f"run {index}: note stdout underruns {urg} != diagnostics {diag_urg} (diagnostics win)")
    metrics["muted"] = True
    res["metrics"] = metrics
    res["markers"] = {k: v for k, v in markers.items() if not k.startswith("_")}
    return res


def linux_hardware():
    cpu = ""
    try:
        with open("/proc/cpuinfo") as f:
            for line in f:
                if line.startswith("model name"):
                    cpu = line.split(":", 1)[1].strip()
                    break
    except OSError:
        pass
    ram_mb = None
    try:
        with open("/proc/meminfo") as f:
            for line in f:
                if line.startswith("MemTotal:"):
                    ram_mb = int(line.split()[1]) // 1024
                    break
    except (OSError, ValueError, IndexError):
        pass
    return {"cpu": cpu, "ram_mb": ram_mb, "wayland_display_set": bool(os.environ.get("WAYLAND_DISPLAY")),
            "display_set": bool(os.environ.get("DISPLAY"))}


def environment(req, exe):
    env = {"os": platform.platform(), "machine": platform.machine(), "session_requested": req["session"],
           "exe": {"path": os.path.abspath(exe), "sha256": sha256_of(exe)}}
    if req["session"] != "cocoa":
        env.update(linux_hardware())
    if req.get("osz"):
        env["archive_sha256"] = sha256_of(req["osz"])
    return env


def fmt(v, digits=2):
    if v is None:
        return "n/a"
    return f"{v:.{digits}f}"


def table(summary, mac=False):
    rows = [["metric", "median", "p25", "p75", "min", "max", "n"]]
    labels = {"frame_ms_avg": "frame interval avg [ms]", "frame_ms_p50": "frame interval p50 [ms]",
              "frame_ms_p99": "frame interval p99 [ms]", "frame_ms_p99_9": "frame interval p99.9 [ms]",
              "frame_ms_max": "frame interval max [ms]", "frame_ms_work_p99": "frame work p99 [ms]",
              "present_return_p99_ms": "present return gap p99 [ms]", "present_return_p99_9_ms": "present return gap p99.9 [ms]",
              "acquire_p99_ms": "acquire wait p99 [ms]", "submit_p99_ms": "submit p99 [ms]",
              "present_call_p99_ms": "present call p99 [ms]", "gpu_p99_ms": "GPU p99 [ms]",
              "input_p99_ms": "input delay p99 [ms]", "input_to_present_p99_ms": "input to CPU present return p99 [ms]",
              "keyed_hit_p99_ms": "key to estimated output p99 [ms]", "mix_all_hits_p99_ms": "all hits mix p99 [ms]",
              "cpu_pct_one_core": "CPU % of one core (in-app)", "working_set_mb_peak": "working set peak [MiB]",
              "phys_footprint_mb_peak": "physical footprint peak [MiB]",
              "private_mb_peak": "private peak estimate [MiB]", "audio_underruns": "audio underruns (muted device)",
              "audio_max_callback_gap_ms": "audio max callback gap [ms]", "startup_ms": "startup to first gameplay frame [ms]"}
    for key, _path in core.SUMMARY_METRICS:
        if key == ("private_mb_peak" if mac else "phys_footprint_mb_peak"):
            continue
        s = summary.get(key)
        if not s:
            rows.append([labels.get(key, key), "n/a", "n/a", "n/a", "n/a", "n/a", "0"])
        else:
            rows.append([labels.get(key, key), fmt(s["median"]), fmt(s["p25"]), fmt(s["p75"]),
                         fmt(s["min"]), fmt(s["max"]), str(s["n"])])
    w = [max(len(r[i]) for r in rows) for i in range(len(rows[0]))]
    lines = ["  ".join(c.ljust(w[i]) for i, c in enumerate(r)) for r in rows]
    lines.insert(1, "  ".join("-" * x for x in w))
    return "\n".join(lines)


def request_from_args(args):
    frame_limit = args.frame_limit
    if isinstance(frame_limit, str) and frame_limit.isdigit():
        frame_limit = int(frame_limit)
    archive = os.path.abspath(args.osz) if args.osz else None
    map_md5 = args.map_md5
    if archive == DEFAULT_OSZ and args.pick == 1 and map_md5 is None:
        map_md5 = DEFAULT_HARD_MD5
    return {"session": args.session, "backend": args.backend, "display_mode": args.display_mode,
            "frame_limit": frame_limit, "size": args.size, "fullscreen_size": args.fullscreen_size,
            "map_md5": map_md5, "map_words": None if archive else args.map_words,
            "osz": archive, "assets": os.path.abspath(args.assets) if archive else None, "pick": args.pick, "seconds": args.seconds,
            "start_at_ms": args.start_at_ms, "mods": args.mods, "skin": args.skin, "gpu_timing": args.gpu_timing,
            "pure": shared.is_pure_binary(args.exe)}


def build_parser(platform_name="linux"):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    mac = platform_name == "macos"
    target = os.environ.get("CARGO_TARGET_DIR") or os.path.join(REPO, "target")
    ap.add_argument("--exe", default=os.path.join(target, "release", "osu-app"),
                    help="native release executable" + (" or osu-rs.app" if mac else ""))
    if mac:
        ap.set_defaults(session="cocoa", backend="metal", map_words=None)
        ap.add_argument("--osz", default=DEFAULT_OSZ, help="archive to import in isolation (default Renatus)")
    else:
        ap.add_argument("--session", choices=("auto", "wayland", "x11"), default="auto",
                        help="display session: wayland needs WAYLAND_DISPLAY, x11 needs DISPLAY")
        ap.add_argument("--backend", choices=core.BACKENDS, default="vulkan", help="graphics backend")
        maps = ap.add_mutually_exclusive_group()
        maps.add_argument("--map-words", default=DEFAULT_MAP_WORDS, help="library search (default gaster blaster)")
        maps.add_argument("--osz", help="import this archive in isolation instead of searching the library")
    ap.add_argument("--assets", default=os.environ.get("OSU_RS_ASSETS") or os.path.join(REPO, ".assets", "lazer"),
                    help="extracted lazer assets for isolated archive runs")
    ap.add_argument("--display-mode", choices=core.DISPLAY_MODES, default="borderless",
                    help="window mode, applied in the temp settings and with --display")
    ap.add_argument("--frame-limit", default="1000",
                    help="frame limit: unlimited, vsync or a number (default 1000, the Windows muted preset's cap)")
    ap.add_argument("--size", default=None, help="windowed size WxH (at least 640x480); needs --display-mode windowed")
    ap.add_argument("--fullscreen-size", default=None, help="fullscreen WxH in the temp settings (default: the game's 9999x9999 native sentinel)")
    ap.add_argument("--map-md5", help="require the selected .osu file to match this hash (default: pin the first run)")
    ap.add_argument("--pick", type=int, default=1, help="which library match to play (1-based)")
    ap.add_argument("--mods", default=None, help="mods for the play, e.g. DT (passed through; default none)")
    ap.add_argument("--skin", default="argon", help="skin for the play (default argon, as on Windows)")
    ap.add_argument("--gpu-timing", action="store_true", help="require GPU timestamp queries (adds measurement overhead)")
    ap.add_argument("--start-at", dest="start_at_ms", type=float, default=None,
                    help="begin the play at this map time in ms (a dense section), instead of the lead-in")
    ap.add_argument("--seconds", type=float, default=30, help="measured play length after attach (--exit-after), at least 5")
    ap.add_argument("--runs", type=int, default=3, help="repeated plays under the same setup (at least 8 for a publishable median)")
    ap.add_argument("--startup-timeout", type=float, default=120, help="seconds allowed to reach the first gameplay frame")
    ap.add_argument("--out", default=None, help="output folder (default: a new temp folder; never inside the repo)")
    ap.add_argument("--dry-run", action="store_true", help="print the plan (commands, env differences, settings) and exit; starts nothing")
    return ap


def preflight(req, exe, dry_run):
    """Dry runs on any host are allowed without an executable or a game archive."""
    errs = core.check_request(req)
    if not dry_run:
        host = "darwin" if req["session"] == "cocoa" else "linux"
        if not sys.platform.startswith(host):
            errs.append(f"native {host} required, this machine is {sys.platform} (use --dry-run here)")
        if req.get("osz"):
            if not os.path.isfile(req["osz"]):
                errs.append(f"missing beatmap archive: {req['osz']}")
            if not os.path.isfile(os.path.join(req["assets"], "Textures.Cursor.menu-cursor.png")):
                errs.append(f"missing extracted lazer resources under {req['assets']} (pass --assets)")
        if req["session"] == "auto" and not (os.environ.get("WAYLAND_DISPLAY") or os.environ.get("DISPLAY")):
            errs.append("no desktop display in this shell (set WAYLAND_DISPLAY or DISPLAY)")
        if not os.path.isfile(exe):
            errs.append(f"osu-app not found at {exe} (build the release first, or pass --exe)")
        elif not os.access(exe, os.X_OK):
            errs.append(f"{exe} is not executable")
    _, env_errs = core.build_env(req, os.environ.copy(), "<diag>", "<settings>")
    errs += env_errs
    return errs


def main(argv=None, platform_name="linux"):
    mac = platform_name == "macos"
    args = build_parser(platform_name).parse_args(argv)
    if mac and args.exe.rstrip("/").endswith(".app"):
        bundle = args.exe.rstrip("/")
        args.exe = os.path.join(bundle, "Contents", "MacOS", os.path.basename(bundle)[:-4])
    req = request_from_args(args)
    errs = preflight(req, args.exe, args.dry_run)
    if not math.isfinite(args.startup_timeout) or args.startup_timeout <= 0:
        errs.append("--startup-timeout requires a finite positive number")
    if errs:
        for e in errs:
            print(f"osu-rs bench: error: {e}", file=sys.stderr)
        return 1
    if args.runs < 1:
        print("osu-rs bench: error: --runs must be at least 1", file=sys.stderr)
        return 1
    if args.dry_run:
        out_dir = resolve_out(args.out) if args.out else "<new temporary directory>"
        settings = core.build_settings(req)
        env, _ = core.build_env(req, os.environ.copy(), os.path.join(out_dir, "run01", "diag"),
                                 os.path.join(out_dir, "run01", "osu-rs-settings.json"))
        print("dry run: nothing started\n")
        print(f"output folder: {out_dir}\ncommand ({args.runs} identical runs):")
        print("  " + shlex.join(core.build_command(req, args.exe)))
        print("temp settings (osu-rs-settings.json):")
        print(json.dumps(settings, indent=2))
        print("relevant env differences in the child:")
        keys = ["WGPU_BACKEND", "OSU_RS_SETTINGS", "OSU_RS_DIAG_DIR", "OSU_RS_GPU_TIMING",
                "HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME", "XDG_CONFIG_HOME", "APPDATA", "LOCALAPPDATA"]
        if not mac:
            keys += ["WAYLAND_DISPLAY", "WAYLAND_SOCKET", "DISPLAY"]
        if req["osz"]:
            keys += ["OSU_RS_SONGS", "OSU_RS_NO_LAZER", "OSU_RS_ASSETS"]
        for k in keys:
            print(f"  {k}={env.get(k, '<unset>')}")
        print(f"preflight errors: {errs or 'none'}")
        return 0
    out_dir = resolve_out(args.out) if args.out else tempfile.mkdtemp(prefix=f"osu-rs-{platform_name}-bench-")
    os.makedirs(out_dir, exist_ok=True)
    log(f"output folder: {out_dir}")
    env = environment(req, args.exe)
    runs, failures = [], []
    for i in range(1, args.runs + 1):
        try:
            res = run_one(req, args.exe, out_dir, i, args.startup_timeout)
        except (RunFailure, OSError, json.JSONDecodeError) as e:
            failures.append({"run": i, "reason": str(e)})
            log(f"run {i}: FAILED: {str(e).splitlines()[0]}")
            continue
        m = res["metrics"]
        if not req["map_md5"]:
            req["map_md5"] = m["map"]["md5"]
        runs.append(res)
        fi = m.get("frame_interval") or {}
        log(f"run {i}: frames {fi.get('count')}, interval p99 {fmt(fi.get('p99_ms'))} ms, "
            f"startup {fmt(m.get('startup_ms'), 0)} ms, underruns {(m.get('audio') or {}).get('underruns')}")
    summary = core.summarize_runs(runs)
    complete, reasons = core.scenario_status(args.runs, runs, failures)
    text = table(summary, mac)
    print()
    print(text)
    if not complete:
        print("\nINCOMPLETE:")
        for r in reasons:
            print(f"  {r}")
    result = {
        "schema": 1, "finished": dt.datetime.now(dt.timezone.utc).isoformat(),
        "complete": complete, "incomplete_reasons": reasons,
        "request": {k: v for k, v in req.items()},
        "environment": env, "runs": runs, "failures": failures, "summary": summary,
        "notes": ["frame_interval is in-app time between frame starts, not displayed frames",
                  "audio runs muted (--mute: volumes 0, device still serving callbacks); underruns are callback-scheduling counts",
                  "macOS resident and physical footprint peaks are sampled by the app" if mac else
                  "external /proc sampler polls the game pid at 2 Hz; the game's workers are threads of that pid"],
    }
    path = os.path.join(out_dir, f"{platform_name}-bench-results.json")
    with open(path, "w") as f:
        json.dump(result, f, indent=2)
    with open(os.path.join(out_dir, f"{platform_name}-bench-results.txt"), "w") as f:
        f.write(text + ("\n\nINCOMPLETE:\n" + "\n".join(reasons) if not complete else "") + f"\nresults: {path}\n")
    print(f"\nresults: {path}")
    return 0 if complete else 2


if __name__ == "__main__":
    sys.exit(main())
