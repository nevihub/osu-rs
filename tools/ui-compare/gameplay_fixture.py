#!/usr/bin/env python
"""Runs one gameplay fixture on both sides and compares them (see gameplay_diff.py for what is compared).

usage: python tools/ui-compare/gameplay_fixture.py --map reference/maps/linear.osu --skin classic \
           --times 5600,5900,6016 --out <folder> [--mods HR] [--size 1920x1080] [--no-oracle] [--no-ours]

Needs: the built oracle (`ORACLE_EXE`, default V:/cargo-target/ui-shot-bin/lazer-oracle.exe) with `DOTNET_ROOT` set to the
project-local .NET, and our app (`OSU_APP_EXE`, default V:/cargo-target/osu-rs-w2/debug/osu-app.exe; build it with
`cargo run -p osu-app -- ...` or `cargo test`). Run from the repository root.

Times are gameplay times (ms of the map clock). The oracle's clock `time` is `gameplay - lead_in + 256`: the player's
gameplay clock starts 64 steps (256 ms) after the screen settled (PROVEN: `time - gameplay_time` is 256 on every
snapshot of reference/golden/ui/player-*.json), and at `time` 0 it stands at the lead-in start (`min(0, first object -
max(2000, preempt))`; -1968 on repeat_sliders.osu: gameplay_time 0 -> -1968, 3000 -> 776.005). The lead-in is read
from our fixture file, so ours runs first. One extra oracle snapshot at time 1000 (the screen has faded in, no objects yet) is the background
frame for the pixel mask.

Ours is the real game's offscreen path by default (`osu-app --mute --auto --png-dir D --times T`, with a temp settings file that
sets the lazer presentation: lazer's playfield and HUD, as the player sees them), so the compare is pixels only. `--painter`
runs the old `--fixture` painter instead: it has no lazer playfield or HUD, but its dump lists every drawn piece and sample, which
the piece-by-piece parts and samples compare of gameplay_diff.py needs. Even the default run makes one painter pass at the first
time: nothing else prints the lead-in start and the playfield layout that the oracle clock and the pixel boxes use.
"""
import argparse
import json
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
CLOCK_START_MS = 256.0
# an oracle time at which the player has faded in and no hit object shows yet: the background frame for the pixel check
BG_TIME_MS = 1000.0


def run(cmd, env=None):
    print("+", " ".join(cmd), flush=True)
    r = subprocess.run(cmd, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    if r.returncode != 0:
        sys.exit(f"failed ({r.returncode}): {' '.join(cmd)}\n{r.stdout[-2000:]}")
    return r.stdout


def OSU_EXE():
    return os.environ.get("OSU_APP_EXE", "V:/cargo-target/osu-rs-w1/debug/osu-app.exe")


def real_ours(args, out, ours_json, oracle_json, times):
    """Our side through the game's own offscreen path: the pictures at the oracle's real gameplay times, then an `ours.json` of
    pictures only (no pieces, no samples) that gameplay_diff.py compares by pixels."""
    if os.path.exists(oracle_json):
        snaps = json.load(open(oracle_json))["snapshots"]
        times = sorted(s["gameplay_time"] for s in snaps if s["time"] != BG_TIME_MS)
    settings = os.path.join(out, "settings.json")
    with open(settings, "w") as f:
        json.dump({"presentation": "lazer"}, f)  # a temp file: never the player's own settings
    pdir = os.path.join(out, "ours-frames")
    cmd = [OSU_EXE(), "--mute", "--osu", args.map, "--skin", args.skin, "--size", args.size, "--png-dir", pdir,
           "--times", ",".join(f"{t:.4f}" for t in times)]
    if args.replay:
        cmd += ["--replay", args.replay]
    else:
        cmd.append("--auto")
    if args.mods:
        cmd += ["--mods", args.mods]
    run(cmd, dict(os.environ, OSU_RS_SETTINGS=settings))
    doc = json.load(open(ours_json))  # the painter pass: size, layout, lead-in start
    doc["snapshots"] = [{"gameplay_time": t, "png": f"ours-frames/frame_{max(t, 0.0):08.0f}.png", "objects": [], "bodies": []} for t in times]
    doc["pixels_only"] = True
    doc.pop("trace", None)
    with open(ours_json, "w") as f:
        json.dump(doc, f)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--map", required=True)
    ap.add_argument("--skin", default="classic")
    ap.add_argument("--times", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--mods", default="")
    ap.add_argument("--replay", default="", help="a frames file (perturb or autoplay) played instead of the autoplay; made absolute (the oracle hangs on a relative path)")
    ap.add_argument("--name", default="", help="output sub-folder name (default: map-skin-mods)")
    ap.add_argument("--size", default="1920x1080")
    ap.add_argument("--no-oracle", action="store_true")
    ap.add_argument("--no-ours", action="store_true")
    ap.add_argument("--painter", action="store_true", help="ours is the old --fixture painter (parts and samples compare) instead of the real offscreen path (pixels only)")
    args = ap.parse_args()
    times = [float(t) for t in args.times.split(",")]
    name = os.path.splitext(os.path.basename(args.map))[0] + "-" + args.skin + (("-" + args.mods.replace("+", "")) if args.mods else "")
    if args.name:
        name = args.name
    if args.replay:
        args.replay = os.path.abspath(args.replay)
    out = os.path.join(args.out, name)
    os.makedirs(out, exist_ok=True)
    ours_json = os.path.join(out, "ours.json")
    oracle_json = os.path.join(out, "oracle.json")

    if not args.no_ours:
        exe = OSU_EXE()
        cmd = [exe, "--mute", "--osu", args.map, "--skin", args.skin, "--size", args.size, "--fixture", out, "--fixture-name", "ours", "--times", ",".join(f"{t:g}" for t in times)]
        if args.mods:
            cmd += ["--mods", args.mods]
        if args.replay:
            cmd += ["--replay", args.replay]
        if not args.painter:
            cmd[cmd.index("--times") + 1] = f"{times[0]:g}"  # one picture: only the lead-in start and the layout are read
        run(cmd)
    lead = json.load(open(ours_json))["lead_in_start"]

    if not args.no_oracle:
        exe = os.environ.get("ORACLE_EXE", os.path.join(HERE, "../lazer-oracle/bin/lazer-oracle.exe"))
        env = dict(os.environ)
        env.setdefault("DOTNET_ROOT", os.path.abspath(os.path.join(HERE, "../../.tools/dotnet")))
        # an oracle time is a multiple of the 4 ms step: take the first step at or after the wanted gameplay time
        ot = sorted({BG_TIME_MS} | {float(-(-(t - lead + CLOCK_START_MS) // 4) * 4) for t in times})
        cmd = [exe, "ui-tree", "player", "--require-silent-audio", "--map", args.map, "--only-present", "--skin", args.skin, "--trace", "--pixels", "--size", args.size,
               "--times", ",".join(f"{t:g}" for t in ot), "-o", oracle_json]
        if args.mods:
            cmd += ["--mods", args.mods]
        if args.replay:
            cmd += ["--replay", args.replay]
        run(cmd, env)
    if os.path.exists(oracle_json):
        # The oracle's gameplay clock is not always on its 4 ms grid (right after the lead-in it runs up to 2 ms off, see
        # lazer's InterpolatingFramedClock hand-over): ours captures at the gameplay times the oracle really had.
        if not args.no_ours and args.painter:
            snaps = json.load(open(oracle_json))["snapshots"]
            exact = sorted(s["gameplay_time"] for s in snaps if s["time"] != BG_TIME_MS)
            if len(exact) == len(times) and any(abs(e - t) > 1e-3 for e, t in zip(exact, sorted(times))):
                cmd = [OSU_EXE(), "--mute", "--osu", args.map, "--skin", args.skin, "--size", args.size, "--fixture", out, "--fixture-name", "ours", "--times", ",".join(f"{t:.4f}" for t in exact)]
                if args.mods:
                    cmd += ["--mods", args.mods]
                if args.replay:
                    cmd += ["--replay", args.replay]
                run(cmd)

    if not args.no_ours and not args.painter:
        real_ours(args, out, ours_json, oracle_json, times)

    report = os.path.join(out, "report.json")
    bg = os.path.join(out, f"oracle.t{BG_TIME_MS:g}.png")
    cmd = [sys.executable, os.path.join(HERE, "gameplay_diff.py"), oracle_json, ours_json, "--report", report, "--bg", bg]
    out_text = run(cmd)
    with open(os.path.join(out, "summary.txt"), "w") as f:
        f.write(out_text)
    print(out_text)


if __name__ == "__main__":
    main()
