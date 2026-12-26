#!/usr/bin/env python3
"""Speed budgets: times and memory of the hot paths against `speed-budgets.json`. Run it through `speed-budget.sh`.

    python3 tools/check/speed_budget.py                 # runs each measure RUNS times (default 3), takes the minimum
    python3 tools/check/speed_budget.py --runs 10 --calibrate    # prints min / median / max per measure, no verdict
    python3 tools/check/speed_budget.py --only renderer,memory   # a group: playfield, scroll, pp, renderer, memory
    python3 tools/check/speed_budget.py --skip-build

Each measure is the minimum over the runs (noise only adds time), compared with its budget; one over budget exits 1.
Cross-platform except the memory group: its numbers come from the Windows peak working-set/private counters
(see `tools/bench/memrun.py`), so on a non-Windows host that group is reported as unsupported and not run --
never as run (there is no PresentMon measure in this script). Asking for `--only memory` where it cannot run
exits 1, because then nothing ran; in a full run the unsupported group is named in the final line instead.
"""
import argparse
import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
# memrun is imported lazily, inside group_memory: it loads the Windows psapi DLL at import time, so importing
# it here would kill every group on a non-Windows host before anything ran.
sys.path.insert(0, str(ROOT / "tools" / "bench"))

PROFILE = os.environ.get("SPEED_BUDGET_PROFILE", "fasttest")
_WINDOWS_PATH = re.compile(r"^[A-Za-z]:[\\/]|^\\\\")


def sane_metadata_target(path, *, is_windows):
    """Keep Cargo's resolved folder unless a shared Windows config points to a drive on Unix."""
    if is_windows or not (_WINDOWS_PATH.match(path) or re.search(r"/[A-Za-z]:/", path)):
        p = Path(path)
        return p if p.is_absolute() else ROOT / p
    return ROOT / "target"


def _target_dir():
    """Where cargo builds: CARGO_TARGET_DIR when set (respected as given), else what cargo itself resolves."""
    if os.environ.get("CARGO_TARGET_DIR"):
        return Path(os.environ["CARGO_TARGET_DIR"])
    r = subprocess.run(["cargo", "metadata", "--format-version", "1", "--no-deps"], cwd=ROOT, capture_output=True, text=True,
                       encoding="utf8", errors="replace")
    if r.returncode != 0:
        sys.exit(f"cargo metadata failed: {r.stderr.strip()[:300]}")
    return sane_metadata_target(json.loads(r.stdout)["target_directory"], is_windows=os.name == "nt")


TARGET = _target_dir()
BIN = TARGET / PROFILE
EXE = ".exe" if os.name == "nt" else ""
MAPS = ROOT / "reference" / "maps"


def cargo(*args, capture=False):
    cmd = ["cargo", args[0], "--profile", PROFILE, *args[1:]]
    return subprocess.run(cmd, cwd=ROOT, env=dict(os.environ, CARGO_TARGET_DIR=str(TARGET)),
                          capture_output=capture, text=True, encoding="utf8", errors="replace")


def test_lines(package, test, filter_, tag="BUDGET"):
    """Runs the ignored budget tests of one test binary and returns {name: value} from their `BUDGET name value` lines."""
    r = cargo("test", "-p", package, "--test", test, "--", "--ignored", "--nocapture", "--test-threads=1", filter_, capture=True)
    out = r.stdout + r.stderr
    vals = {m.group(1): float(m.group(2)) for m in re.finditer(rf"{tag} (\w+) ([0-9.]+)", out)}
    if r.returncode != 0 or not vals:
        sys.stderr.write(out[-3000:])
        raise SystemExit(f"{package} {test} {filter_}: failed or printed no BUDGET line")
    return vals


def group_playfield():
    return test_lines("osu-lazer", "no_alloc", "budget_playfield")


def group_scroll():
    return test_lines("osu-lazer", "no_alloc", "budget_song_select_scroll")


def group_pp():
    exe = BIN / "examples" / f"live_pp_bench{EXE}"
    r = subprocess.run([str(exe), str(MAPS / "long_hard.osu")], capture_output=True, text=True)
    if r.returncode != 0:
        raise SystemExit(f"live_pp_bench exited with {r.returncode}: " + r.stdout + r.stderr)
    out = {}
    for m in re.finditer(r"long_hard\.osu (\S+): \d+ objects, make ([0-9.]+) ms, all next calls ([0-9.]+) ms", r.stdout):
        out[f"pp_{m.group(1).lower().replace('+', '_')}_next_ms"] = float(m.group(3))
        out[f"pp_{m.group(1).lower().replace('+', '_')}_make_ms"] = float(m.group(2))
    if not out:
        raise SystemExit("live_pp_bench printed nothing: " + r.stdout + r.stderr)
    return out


def app_env(settings, tmp, bench):
    sf = Path(tmp) / "settings.json"
    sf.write_text(json.dumps(settings))
    env = dict(os.environ, OSU_RS_SETTINGS=str(sf))
    if bench:
        env["OSU_RS_BENCH"] = "1"
    return env


def app_args(tmp, size="1920x1080"):
    return ["--mute", "--osu", str(MAPS / "long_hard.osu"), "--png-dir", str(Path(tmp) / "png"), "--size", size,
            "--from", "20000", "--to", "40000", "--step", "500"]


def renderer_budget(budgets, backend):
    # Only the two CPU metrics have DX12-specific thresholds. A fallback adapter
    # must use its own limits, regardless of the requested WGPU_BACKEND.
    if backend != "Dx12":
        return budgets
    return {key: entry.get("dx12", entry) if key in ("frame_off_cpu_ms", "frame_scaled_cpu_ms") else entry
            for key, entry in budgets.items()}


def group_renderer(backends):
    out = {}
    exe = BIN / f"osu-app{EXE}"
    for label, scaling in (("off", "Off"), ("scaled", "Everything")):
        with tempfile.TemporaryDirectory() as tmp:
            env = app_env({"screen_scaling": scaling}, tmp, True)
            r = subprocess.run([str(exe), *app_args(tmp)], capture_output=True, text=True, env=env)
            m = re.search(r"median paint\+render\+idle ([0-9.]+) ms, median render cpu ([0-9.]+) ms", r.stdout)
            if r.returncode or not m:
                raise SystemExit(f"osu-app renderer probe failed (exit {r.returncode}): " + r.stdout[-500:] + r.stderr[-500:])
            backend = re.search(r"^bench backend: (\w+)$", r.stdout, re.MULTILINE)
            if not backend:
                raise SystemExit("renderer probe did not report its backend")
            backends.add(backend.group(1))
            if len(backends) != 1:
                raise SystemExit("renderer backend changed during measurement")
            out[f"frame_{label}_total_ms"] = float(m.group(1))
            out[f"frame_{label}_cpu_ms"] = float(m.group(2))
    return out


def unsupported_reason(group, platform=None):
    """Why `group` cannot run on this platform, or None when it can. Only memory is platform-bound: its
    peak working-set/private numbers are Windows OS counters (tools/bench/memrun.py); no PresentMon
    measure exists in this script, so nothing here is silently dressed up as one."""
    if group == "memory" and (platform or os.name) != "nt":
        return "memory is unsupported on this platform: peak working-set/private counters are Windows-only (tools/bench/memrun.py)"
    return None


def runnable_groups(groups, platform=None):
    return [g for g in groups if unsupported_reason(g, platform) is None]


def group_memory():
    reason = unsupported_reason("memory")
    if reason:
        raise SystemExit(reason + "; memory not run")
    import memrun  # noqa: PLC0415 -- lazy: memrun loads psapi at import, Windows only

    exe = BIN / f"osu-app{EXE}"
    with tempfile.TemporaryDirectory() as tmp:
        env = app_env({}, tmp, True)
        r = memrun.run([str(exe), *app_args(tmp, "1280x720")], env=env)
    if r["exit"] != 0:
        raise SystemExit(f"osu-app exited with {r['exit']}")
    return {"play_peak_working_set_mb": r["peak_ws"], "play_peak_private_mb": r["peak_private"]}


GROUPS = {"playfield": group_playfield, "scroll": group_scroll, "pp": group_pp, "renderer": group_renderer, "memory": group_memory}


# the measures of each group, to notice a budget whose measure has vanished
GROUP_KEYS = {
    "playfield": ("playfield_argon_ms", "playfield_file_skin_ms"),
    "scroll": ("song_select_scroll_mean_ms", "song_select_scroll_p99_ms"),
    "pp": ("pp_nm_next_ms", "pp_hd_dt_fl_next_ms"),
    "renderer": ("frame_off_total_ms", "frame_off_cpu_ms", "frame_scaled_total_ms", "frame_scaled_cpu_ms"),
    "memory": ("play_peak_working_set_mb", "play_peak_private_mb"),
}


def build():
    steps = [("test", "-p", "osu-lazer", "--test", "no_alloc", "--no-run"), ("build", "-p", "osu-app"), ("build", "-p", "osu-pp", "--examples")]
    for s in steps:
        r = cargo(*s, capture=True)
        if r.returncode != 0:
            sys.stderr.write((r.stdout + r.stderr)[-3000:])
            raise SystemExit(f"cargo {' '.join(s)} failed")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--runs", type=int, default=3)
    ap.add_argument("--only", default=",".join(GROUPS))
    ap.add_argument("--calibrate", action="store_true")
    ap.add_argument("--skip-build", action="store_true")
    ap.add_argument("--budgets", default=str(Path(__file__).with_name("speed-budgets.json")))
    a = ap.parse_args()
    if a.runs < 1:
        ap.error("--runs must be positive")
    budgets = json.loads(Path(a.budgets).read_text(encoding="utf8"))
    groups = [g for g in a.only.split(",") if g]
    unknown = [g for g in groups if g not in GROUPS]
    if unknown:
        ap.error(f"unknown group(s): {', '.join(unknown)} (known: {', '.join(GROUPS)})")
    unsupported = {g: unsupported_reason(g) for g in groups}
    unsupported = {g: why for g, why in unsupported.items() if why}
    selected = runnable_groups(groups)
    for g, why in unsupported.items():
        print(f"note: {why}; {g} not run", file=sys.stderr)
    if not selected:
        print("no runnable measures: every selected group is unsupported on this platform; nothing was run")
        return 1
    if not a.skip_build:
        build()
    runs = {}
    backends = set()
    for i in range(a.runs):
        for g in selected:
            measurements = group_renderer(backends) if g == "renderer" else GROUPS[g]()
            for k, v in measurements.items():
                runs.setdefault(k, []).append(v)
        print(f"run {i + 1}/{a.runs} done", file=sys.stderr)
    if backends:
        backend = backends.pop()
        print(f"renderer backend: {backend}", file=sys.stderr)
        budgets = renderer_budget(budgets, backend)
    if a.calibrate:
        print(json.dumps({k: {"min": min(v), "median": sorted(v)[len(v) // 2], "max": max(v), "runs": len(v)} for k, v in runs.items()}, indent=1))
        return 0
    bad = 0
    print(f"{'measure':34} {'min of ' + str(a.runs):>10} {'budget':>10}  unit  verdict")
    for k, v in sorted(runs.items()):
        b = budgets.get(k)
        if b is None:
            print(f"{k:34} {min(v):10.3f} {'-':>10}  {'':4}  NO BUDGET (add it to speed-budgets.json)")
            bad += 1
            continue
        ok = min(v) <= b["budget"]
        bad += not ok
        print(f"{k:34} {min(v):10.3f} {b['budget']:10.3f}  {b['unit']:4}  {'ok' if ok else 'OVER BUDGET'}")
    for k in budgets:
        if k not in runs and any(k in GROUP_KEYS.get(g, ()) for g in groups if g not in unsupported):
            print(f"{k:34} {'missing':>10}  the measure did not run")
            bad += 1
    if unsupported:
        for g in unsupported:
            keys = GROUP_KEYS.get(g, ())
            print(f"{g:34} {'unsupported':>10}  {'/'.join(keys)}: Windows-only measures, not run on this platform")
    tail = f" ({', '.join(unsupported)} unsupported on this platform, not run)" if unsupported else ""
    if bad:
        print(f"{bad} measure(s) over budget or without one{tail}")
    elif unsupported:
        print(f"all runnable measures within budget{tail}")
    else:
        print("all within budget")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
