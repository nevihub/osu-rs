#!/usr/bin/env python
"""Side-by-side videos (lazer left, osu-rs right) of the same screen over the same time. See README.md.

usage: python tools/video-compare/video_compare.py [--clips main-menu,player,...] [--out <folder>] [--fps 60] [--size 1280x720]
Run from the repository root (any worktree). Videos are for finding leads, not proof.
"""
import argparse
import importlib.util
import json
import os
import shutil
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))

# The clock maths (oracle time = gameplay - lead-in + 256, 4 ms grid) is tools/ui-compare/gameplay_fixture.py's; reuse its constants.
_spec = importlib.util.spec_from_file_location("gameplay_fixture", os.path.join(ROOT, "tools", "ui-compare", "gameplay_fixture.py"))
gf = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(gf)

# name -> target, map, skin, start ms (gameplay time for the player), duration ms.
# main-menu, song-select, player-loader and results: osu-app draws them with `--screen` (offscreen_screens.rs) on the oracle's clock, so
# `start` is screen time (ms of the oracle's 4 ms clock). song-select has the oracle's 3 made-up scores (`--scores 3`), whose rows the
# oracle loads in wall time (1.7 s or later), so its clip starts there.
CLIPS = {
    "main-menu": dict(target="main-menu", map="linear.osu", start=0, dur=3000),
    "song-select": dict(target="song-select", map="linear.osu", start=1700, dur=3000, scores=3),
    # player-loader: the oracle's hidden window is not active and its player loads in wall time; `inactive` pins both (golden `loader-px`):
    # the load takes no screen time and the screen ends in "Loading paused...", on both sides
    "player-loader": dict(target="player-loader", map="linear.osu", start=0, dur=3000, inactive=True),
    "player": dict(target="player", map="linear.osu", skin="argon", start=5400, dur=3000),
    "player-spinner": dict(target="player", map="spinner_heavy.osu", skin="argon", start=43900, dur=3000),
    "results": dict(target="results", map="linear.osu", start=0, dur=3000),
}
DEFAULT_SET = ["main-menu", "song-select", "player-loader", "player", "player-spinner", "results"]
OURS_OFFSCREEN = {"player", "main-menu", "song-select", "player-loader", "results"}  # targets osu-app can draw offscreen
SKIP_REASON = "osu-app has no offscreen mode for this screen"


def run(cmd, env=None):
    print("+", " ".join(cmd), flush=True)
    r = subprocess.run(cmd, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    if r.returncode != 0:
        sys.exit(f"failed ({r.returncode}): {' '.join(cmd)}\n{r.stdout[-2000:]}")
    return r.stdout


def find_dotnet():
    for p in (os.environ.get("DOTNET_ROOT"), os.path.join(ROOT, ".tools", "dotnet"), "C:/Users/nevi/Documents/osu-rs/.tools/dotnet"):
        if p and any(os.path.isfile(os.path.join(p, exe)) for exe in ("dotnet", "dotnet.exe")):
            return p
    return os.path.join(ROOT, ".tools", "dotnet")


def oracle_exe():
    exe = os.environ.get("ORACLE_EXE", "V:/cargo-target/ui-shot-bin/lazer-oracle.exe")
    if not os.path.exists(exe):
        sys.exit(f"oracle exe missing: {exe}\nbuild: .tools/dotnet/dotnet.exe build tools/lazer-oracle -c Release -o V:/cargo-target/ui-shot-bin")
    return exe


def app_exe():
    exe = os.environ.get("OSU_APP_EXE", "V:/cargo-target/osu-rs-orch/fasttest/osu-app.exe")
    if not os.path.exists(exe):
        sys.exit(f"osu-app exe missing: {exe}\nbuild: CARGO_TARGET_DIR=V:/cargo-target/osu-rs-orch cargo build --profile fasttest -p osu-app --bin osu-app (or set OSU_APP_EXE)")
    return exe


def capture_player(c, out, fps, size):
    """Returns (lazer png paths, ours png paths, gameplay times, seconds ours, seconds oracle)."""
    mp = os.path.abspath(os.path.join(ROOT, "reference", "maps", c["map"]))
    skin = c["skin"]
    n = int(round(c["dur"] * fps / 1000.0))
    times = [c["start"] + i * 1000.0 / fps for i in range(n)]
    ours_json = os.path.join(out, "ours.json")
    oracle_json = os.path.join(out, "oracle.json")
    base = [app_exe(), "--mute", "--osu", mp, "--skin", skin, "--size", size, "--fixture", out, "--fixture-name", "ours"]
    # our app reads its look from the settings file: a temp one with lazer's look, never the player's own settings
    settings = os.path.join(out, "settings.json")
    with open(settings, "w") as f:
        # lazer: OsuConfigManager.cs OsuConfigManager.InitialiseDefaults. The offscreen
        # binary defaults to Practice settings, including disabled hit lighting.
        json.dump({"schema": 2, "presentation": "lazer", "background_dim": 0.7, "hit_lighting": True}, f)
    oenv = dict(os.environ, OSU_RS_SETTINGS=settings)
    # pass 1 (one picture): only the lead-in start of our clock
    t0 = time.time()
    run(base + ["--times", f"{times[0]:g}"], oenv)
    secs_ours = time.time() - t0
    lead = json.load(open(ours_json))["lead_in_start"]
    env = dict(os.environ)
    env["DOTNET_ROOT"] = find_dotnet()
    env.setdefault("ORACLE_TIMEOUT_S", "1800")  # the oracle steps every 4 ms from time 0: a late start takes long
    ot = sorted({gf.BG_TIME_MS} | {float(-(-(t - lead + gf.CLOCK_START_MS) // 4) * 4) for t in times})
    t0 = time.time()
    run([oracle_exe(), "ui-tree", "player", "--require-silent-audio", "--map", mp, "--only-present", "--skin", skin, "--pixels", "--size", size,
         "--times", ",".join(f"{t:g}" for t in ot), "-o", oracle_json], env)
    secs_oracle = time.time() - t0
    osnaps = sorted((s for s in json.load(open(oracle_json))["snapshots"] if s["time"] != gf.BG_TIME_MS), key=lambda s: s["time"])
    exact = [s["gameplay_time"] for s in osnaps]  # our side draws the gameplay times the oracle really had
    # our side is the game's own offscreen play (`--auto --png-dir`: lazer's playfield and HUD, as in the window), not the
    # `--fixture` painter (the old painter: no spins-per-minute text, no Argon HUD). Frames are at the gameplay times the oracle really
    # had (up to 2 ms off the nominal grid: a rolling counter moves ~10 points in 2 ms), and the HUD runs for 5 s before the first one,
    # as lazer's does from the lead-in (the Argon health bar fills up at the start of a play).
    t0 = time.time()
    pdir = os.path.join(out, "frames")
    run([app_exe(), "--mute", "--auto", "--osu", mp, "--skin", skin, "--size", size, "--png-dir", pdir,
         "--times", ",".join(f"{t:.4f}" for t in exact), "--hud-warmup", "5000"], oenv)
    secs_ours += time.time() - t0
    lz = [os.path.join(out, s["png"]) for s in osnaps]
    us = sorted(os.path.join(pdir, f) for f in os.listdir(pdir) if f.endswith(".png"))
    if len(us) != len(lz):
        sys.exit(f"frame count differs: oracle {len(lz)}, ours {len(us)}")
    return lz, us, exact, secs_ours, secs_oracle


def capture_screen(c, out, fps, size):
    """A menu screen (`osu-app --screen`): same return as capture_player. Time is screen time on the oracle's 4 ms grid."""
    mp = os.path.abspath(os.path.join(ROOT, "reference", "maps", c["map"]))
    n = int(round(c["dur"] * fps / 1000.0))
    ot = sorted({float(-(-(c["start"] + i * 1000.0 / fps) // 4) * 4) for i in range(n)})
    env = dict(os.environ)
    env["DOTNET_ROOT"] = find_dotnet()
    env.setdefault("ORACLE_TIMEOUT_S", "1800")
    oracle_json = os.path.join(out, "oracle.json")
    times_arg = ",".join(f"{t:g}" for t in ot)
    cmd = [oracle_exe(), "ui-tree", c["target"], "--require-silent-audio", "--map", mp, "--pixels", "--size", size, "--times", times_arg, "-o", oracle_json]
    if c.get("inactive"):
        cmd += ["--window-inactive", "--freeze-player-load"]
    if c.get("scores"):
        cmd += ["--scores", str(c["scores"])]
    t0 = time.time()
    run(cmd, env)
    secs_oracle = time.time() - t0
    osnaps = sorted(json.load(open(oracle_json))["snapshots"], key=lambda s: s["time"])
    if [s["time"] for s in osnaps] != ot:
        sys.exit(f"the oracle's snapshot times differ from the ones asked for: {[s['time'] for s in osnaps][:5]}")
    # our side: the real screens on the same stepped clock, with a temp settings file with lazer's look (never the player's own)
    settings = os.path.join(out, "settings.json")
    with open(settings, "w") as f:
        json.dump({"presentation": "lazer"}, f)
    oenv = dict(os.environ, OSU_RS_SETTINGS=settings)
    pdir = os.path.join(out, "frames")
    cmd = [app_exe(), "--mute", "--screen", c["target"], "--osu", mp, "--size", size, "--png-dir", pdir, "--times", times_arg]
    if c.get("inactive"):
        cmd += ["--window-inactive"]
    if c.get("scores"):
        cmd += ["--scores", str(c["scores"])]
    t0 = time.time()
    run(cmd, oenv)
    secs_ours = time.time() - t0
    lz = [os.path.join(out, s["png"]) for s in osnaps]
    us = [os.path.join(pdir, f"frame_{max(t, 0.0):08.0f}.png") for t in ot]
    return lz, us, ot, secs_ours, secs_oracle


def ass_time(cs):
    return f"{cs // 360000}:{cs // 6000 % 60:02d}:{cs // 100 % 60:02d}.{cs % 100:02d}"


def write_ass(path, w, h, labels, stamps, fps):
    """Subtitles: a label per half and the gameplay time of each frame (contiguous events, so no frame lacks its time)."""
    head = (f"[Script Info]\nScriptType: v4.00+\nPlayResX: {w * 2}\nPlayResY: {h}\n\n[V4+ Styles]\n"
            "Format: Name,Fontname,Fontsize,PrimaryColour,SecondaryColour,OutlineColour,BackColour,Bold,Italic,Underline,StrikeOut,ScaleX,ScaleY,Spacing,Angle,BorderStyle,Outline,Shadow,Alignment,MarginL,MarginR,MarginV,Encoding\n"
            f"Style: Lbl,Arial,{h // 24},&H0000FFFF,&H0,&H0,&H80000000,1,0,0,0,100,100,0,0,1,2,0,7,12,12,12,1\n"
            f"Style: Tim,Arial,{h // 20},&H00FFFFFF,&H0,&H0,&H80000000,1,0,0,0,100,100,0,0,1,2,0,8,12,12,12,1\n\n"
            "[Events]\nFormat: Layer,Start,End,Style,Name,MarginL,MarginR,MarginV,Effect,Text\n")
    n = len(stamps)
    cs = [round(i * 100.0 / fps) for i in range(n + 1)]
    ev = [f"Dialogue: 0,{ass_time(0)},{ass_time(cs[n])},Lbl,,0,0,0,,{labels[0]}",
          f"Dialogue: 0,{ass_time(0)},{ass_time(cs[n])},Lbl,,{w},0,0,,{labels[1]}"]
    for i, t in enumerate(stamps):
        ev.append(f"Dialogue: 1,{ass_time(cs[i])},{ass_time(cs[i + 1])},Tim,,0,0,0,,t = {t:.0f} ms")
    with open(path, "w", encoding="utf-8") as f:
        f.write(head + "\n".join(ev) + "\n")


def stitch(lz, us, stamps, fps, out_mp4, work, height):
    shutil.rmtree(work, ignore_errors=True)
    os.makedirs(work)
    for i, (a, b) in enumerate(zip(lz, us)):
        shutil.copyfile(a, os.path.join(work, f"l{i:05d}.png"))
        shutil.copyfile(b, os.path.join(work, f"r{i:05d}.png"))
    w = round(height * 16 / 9) // 2 * 2
    write_ass(os.path.join(work, "t.ass"), w, height, ("lazer", "osu-rs"), stamps, fps)
    fl = f"[0:v]scale=-2:{height},setsar=1[a];[1:v]scale=-2:{height},setsar=1[b];[a][b]hstack,subtitles=t.ass,format=yuv420p"
    cmd = ["ffmpeg", "-y", "-v", "error", "-framerate", str(fps), "-i", "l%05d.png", "-framerate", str(fps), "-i", "r%05d.png",
           "-filter_complex", fl, "-c:v", "libx264", "-crf", "20", "-r", str(fps), os.path.abspath(out_mp4)]
    print("+", " ".join(cmd), flush=True)
    r = subprocess.run(cmd, cwd=work, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    if r.returncode != 0:
        sys.exit(f"ffmpeg failed: {r.stdout[-2000:]}")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--clips", default=",".join(DEFAULT_SET), help="comma list of: " + ", ".join(CLIPS))
    ap.add_argument("--out", default=os.path.join(os.environ.get("TEMP", "/tmp"), "osu-rs-video-compare"))
    ap.add_argument("--fps", type=int, default=60)
    ap.add_argument("--slow", type=int, default=1, help="play the video N times slower (a video model that samples 1 frame per second then sees every fps/N-th frame)")
    ap.add_argument("--size", default="1280x720", help="capture size WxH, the same for both sides")
    ap.add_argument("--start", type=float, help="override the clip start (ms)")
    ap.add_argument("--dur", type=float, help="override the clip length (ms)")
    ap.add_argument("--map", help="override the map file name in reference/maps")
    ap.add_argument("--skin", help="override the skin (argon, classic, ...)")
    ap.add_argument("--keep", action="store_true", help="keep the stitching work folder")
    ap.add_argument("--motion", action="store_true", help="write per-frame pixel and motion errors (numpy and Pillow)")
    ap.add_argument("--motion-only", action="store_true", help="measure aligned frames without encoding a video")
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)
    h = int(a.size.split("x")[1])
    for name in a.clips.split(","):
        c = dict(CLIPS[name])
        for k, v in (("start", a.start), ("dur", a.dur), ("map", a.map), ("skin", a.skin)):
            if v is not None and k in c:
                c[k] = v
        if c["target"] not in OURS_OFFSCREEN:
            print(f"{name}: SKIPPED, {SKIP_REASON}")
            continue
        out = os.path.join(a.out, name)
        shutil.rmtree(out, ignore_errors=True)
        os.makedirs(out)
        lz, us, stamps, s_ours, s_oracle = (capture_player if c["target"] == "player" else capture_screen)(c, out, a.fps, a.size)
        if a.motion or a.motion_only:
            spec = importlib.util.spec_from_file_location("media", os.path.join(ROOT, "tools", "differential", "media.py"))
            media = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(media)
            with open(os.path.join(out, "motion.json"), "w") as report:
                json.dump(media.motion(lz, us, stamps), report, indent=1)
            if a.motion_only:
                print(f"{name}: {len(stamps)} frames, {out}/motion.json")
                continue
        mp4 = os.path.join(a.out, f"{name}.mp4")
        t0 = time.time()
        stitch(lz, us, stamps, a.fps / a.slow, mp4, os.path.join(out, "stitch"), h)
        s_stitch = time.time() - t0
        if not a.keep:
            shutil.rmtree(os.path.join(out, "stitch"), ignore_errors=True)
        print(f"{name}: {len(lz)} frames, {len(lz) * a.slow / a.fps:.2f} s (x{a.slow} slower), {mp4} (capture: osu-rs {s_ours:.1f} s, lazer {s_oracle:.1f} s, stitch {s_stitch:.1f} s)")


if __name__ == "__main__":
    main()
