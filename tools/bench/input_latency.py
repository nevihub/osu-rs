#!/usr/bin/env python3
"""Windows: how long a cursor report and a key press wait before a frame shows them, for one or two osu-rs builds.

Starts a real play (muted, own settings file), then sends cursor reports at a fixed rate and Z presses with SendInput
and reads the game's own diagnostics: `motion_to_present` (raw stamp of a report to the return of the present call of
the first frame showing it), `input_to_present` (the same for a press), frame pacing, CPU and memory. Two builds take
turns, so slow drift of the machine hits both.

    python tools/bench/input_latency.py --exe before.exe --exe after.exe --osz map.osz --out DIR
        [--devices mouse:1000,mouse:125,tablet:133] [--seconds 12] [--rounds 3] [--cap 1000]

`mouse` sends relative reports, `tablet` absolute ones. The game window must have the focus: leave the PC alone while it
runs (while another window is in front only a held Z is released, and such a run is marked). No admin rights needed.
"""
import argparse
import ctypes
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import threading
import time
from ctypes import wintypes

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bench_core as core  # noqa: E402


class MouseInput(ctypes.Structure):
    _fields_ = [("dx", wintypes.LONG), ("dy", wintypes.LONG), ("data", wintypes.DWORD), ("flags", wintypes.DWORD),
                ("time", wintypes.DWORD), ("extra", ctypes.c_size_t)]


class KeyInput(ctypes.Structure):
    _fields_ = [("vk", wintypes.WORD), ("scan", wintypes.WORD), ("flags", wintypes.DWORD), ("time", wintypes.DWORD),
                ("extra", ctypes.c_size_t)]


class _Either(ctypes.Union):
    _fields_ = [("mouse", MouseInput), ("key", KeyInput)]


class Input(ctypes.Structure):
    _fields_ = [("type", wintypes.DWORD), ("u", _Either)]


MOVE, ABSOLUTE = 1, 0x8000
KEY_UP, SCANCODE, SCAN_Z = 2, 8, 0x2C


def move(dx, dy, absolute):
    return Input(0, _Either(mouse=MouseInput(dx, dy, 0, MOVE | (ABSOLUTE if absolute else 0), 0, 0)))


def key_z(down):
    return Input(1, _Either(key=KeyInput(0, SCAN_Z, SCANCODE | (0 if down else KEY_UP), 0, 0)))


def send(user32, item):
    user32.SendInput(1, ctypes.byref(item), ctypes.sizeof(Input))


def foreground_pid(user32):
    pid = wintypes.DWORD()
    user32.GetWindowThreadProcessId(user32.GetForegroundWindow(), ctypes.byref(pid))
    return pid.value


def drive(pid, kind, hz, stop):
    """Sends reports on a circle and a press or release every 83 ms until `stop`. Returns reports sent and held back."""
    user32 = ctypes.windll.user32
    ctypes.windll.kernel32.SetThreadPriority(ctypes.windll.kernel32.GetCurrentThread(), 2)
    absolute = kind == "tablet"
    while foreground_pid(user32) != pid:
        if stop.wait(0.005):
            return 0, 0
    start = time.perf_counter()
    sent = away = 0
    at = [0, 0]
    down, next_key = False, start + 0.5
    i = 0
    while not stop.is_set():
        due = start + i / hz
        i += 1
        while (left := due - time.perf_counter()) > 0:
            if left > 0.004:
                time.sleep(left - 0.003)
        now = time.perf_counter()
        if foreground_pid(user32) != pid:
            away += 1
            if down:  # never leave Z held, whichever window is in front
                down = False
                send(user32, key_z(False))
            continue
        angle = (now - start) * 2 * math.pi * 1.5
        if absolute:
            item = move(int(32768 + 6000 * math.cos(angle)), int(32768 + 9000 * math.sin(angle)), True)
        else:
            want = [round(250 * math.cos(angle)), round(250 * math.sin(angle))]
            step = [want[0] - at[0], want[1] - at[1]]
            if step == [0, 0]:
                step[0] = 1 if i % 2 else -1
            at = [at[0] + step[0], at[1] + step[1]]
            item = move(step[0], step[1], False)
        send(user32, item)
        sent += 1
        if now >= next_key:
            down = not down
            send(user32, key_z(down))
            next_key = now + 0.0833
    if down:
        send(user32, key_z(False))
    return sent, away


def newest_play(diag):
    files = sorted(diag.rglob("*.json"), key=lambda p: p.stat().st_mtime)
    for f in reversed(files):
        try:
            data = json.loads(f.read_text(encoding="utf-8"))
        except ValueError:
            continue
        if "motion_to_present" in json.dumps(data):
            return f, data
    return None, None


def find(node, key):
    if isinstance(node, dict):
        if key in node:
            return node[key]
        node = list(node.values())
    if isinstance(node, list):
        for v in node:
            r = find(v, key)
            if r is not None:
                return r
    return None


def run(args, exe, kind, hz, out):
    out.mkdir(parents=True)
    settings = out / "settings.json"
    config = {"schema": 2, "display_mode": args.display, "frame_limit": int(args.cap) if args.cap.isdigit() else args.cap,
              "size_fullscreen": [1920, 1080], "fullscreen_tip_seen": True, "raw_input": not args.window_mouse,
              "volume_master": 0.2, "volume_music": 0.28, "volume_effects": 1.0}
    base_env = dict(os.environ)
    env = dict(os.environ)
    # Pure ignores OSU_RS_SETTINGS: isolate every app-data root and seed the editions' actual profile paths too.
    core.strip_private_env(env, ("OSU_RS_", "OSU_RENDER_"))
    core.isolate_app_data(env, out / "osu-rs-env", platform="windows")
    core.preserve_lazer_readonly(env, base_env, platform="windows")
    core.write_benchmark_settings(settings, config, env, platform="windows")
    env["OSU_RS_SETTINGS"] = str(settings)
    env["OSU_RS_DIAG_DIR"] = str(out / "diag")
    cmd = [str(exe), "--osz", str(args.osz), "--mute", "--no-fail-practice", "--display", args.display, "--exit-after", str(args.seconds + 2)]
    if args.backend:
        cmd += ["--backend", args.backend]
        env["WGPU_BACKEND"] = args.backend
    stop = threading.Event()
    result = {}
    with open(out / "game.log", "w") as log:
        game = subprocess.Popen(cmd, cwd=out, env=env, stdout=log, stderr=subprocess.STDOUT)
        t = threading.Thread(target=lambda: result.update(zip(("sent", "away"), drive(game.pid, kind, hz, stop))))
        t.start()
        try:
            game.wait(args.seconds + 60)
        finally:
            stop.set()
            t.join()
            if game.poll() is None:
                game.kill()
    path, data = newest_play(out / "diag")
    if data is None:
        raise SystemExit(f"no play diagnostics in {out}; see game.log")
    result.update(file=str(path), exit=game.returncode)
    for key in ("motion_to_present", "input_delay", "input_to_present", "present_return_interval", "frame_work", "acquire_wait", "wall_ms", "cpu_ms", "frames",
                "memory_mb", "gpu_memory_mb"):
        value = find(data, key)
        if value is not None:
            result[key] = value
    return result


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--exe", action="append", required=True, type=Path, help="an osu-rs build; repeat to compare")
    ap.add_argument("--osz", required=True, type=Path)
    ap.add_argument("--out", required=True, type=Path, help="new folder for the runs")
    ap.add_argument("--devices", default="mouse:1000,mouse:125,tablet:133")
    ap.add_argument("--seconds", type=float, default=12)
    ap.add_argument("--rounds", type=int, default=3)
    ap.add_argument("--cap", default="1000", help="frame limit setting")
    ap.add_argument("--display", default="fullscreen", choices=("fullscreen", "borderless", "windowed"))
    ap.add_argument("--backend", choices=("auto", "dx12", "vulkan"))
    ap.add_argument("--window-mouse", action="store_true", help="high precision mouse off: the window's cursor events")
    args = ap.parse_args()
    if sys.platform != "win32":
        ap.error("Windows only")
    args.osz = args.osz.resolve()
    exes = [e.resolve() for e in args.exe]
    rows = []
    for device in args.devices.split(","):
        kind, hz = device.split(":")
        for r in range(args.rounds):
            order = exes if r % 2 == 0 else exes[::-1]
            for exe in order:
                res = run(args, exe, kind, float(hz), (args.out / f"{kind}{hz}-{r}-{exe.stem}").resolve())
                rows.append(dict(device=device, round=r, exe=exe.stem, **res))
                m = res.get("motion_to_present") or {}
                print(device, r, exe.stem, "sent", res["sent"], "away", res["away"], json.dumps(m), flush=True)
                (args.out / "results.json").write_text(json.dumps(rows, indent=1))
                time.sleep(1.5)


if __name__ == "__main__":
    main()
