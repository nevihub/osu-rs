"""Generate private differential cases. Stop at the first mismatch and shrink the replay."""
import argparse
import json
import os
from pathlib import Path
import random
import re
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
ORACLE = ROOT / "tools/lazer-oracle/bin/Release/net10.0/lazer-oracle.dll"
TEST = "golden_judge::every_judge_file_matches_lazer"


def chart(seed):
    rng = random.Random(seed)
    rows = ["osu file format v14", "", "[General]", "Mode:0", "AudioFilename: silence.mp3",
            "[Metadata]", "Title:Differential", "Artist:Test", "Creator:Test", "Version:Seed",
            "[Difficulty]", "HPDrainRate:3", "CircleSize:4", f"OverallDifficulty:{seed % 11}",
            "ApproachRate:8", "SliderMultiplier:1.4", "SliderTickRate:1", "[TimingPoints]",
            "0,500,4,2,0,100,1,0", "8500,-50,4,2,0,100,0,0", "11000,180,4,2,0,100,1,0",
            "13000,1200,4,2,0,100,1,0", "[HitObjects]"]
    t = 6000
    for i in range(32):
        x, y = rng.randrange(80, 360), rng.randrange(64, 320)
        obj = f"2,0,L|{x + 96}:{y},2,96" if i % 7 == 3 else "1,0"
        rows.append(f"{x},{y},{t},{obj}")
        t += rng.choice((75, 125, 250, 400, 600)) if i % 9 else 0
    rows.append(f"256,192,{t+1500},8,0,{t+3000}")
    return "\n".join(rows) + "\n"


def shrink(frames, fails):
    # Delta debugging. Keep the two endpoint frames so the playback interval stays fixed.
    parts = 2
    while len(frames) > 2:
        width = (len(frames) - 3) // parts + 1
        for start in range(1, len(frames) - 1, width):
            trial = frames[:start] + frames[min(start + width, len(frames) - 1):]
            if fails(trial):
                frames = trial
                parts = max(2, parts - 1)
                break
        else:
            if width == 1:
                break
            parts *= 2
    return frames


def oracle(*args):
    subprocess.run(["dotnet", ORACLE, *args, "--require-silent-audio"], check=True, timeout=180)


def binary():
    build = subprocess.check_output(["cargo", "test", "--locked", "--profile", "fasttest",
                                     "-p", "osu-judge", "--test", "it", "--no-run", "--message-format=json"])
    return next(msg["executable"] for msg in map(json.loads, build.splitlines())
                if msg.get("executable") and msg["target"]["name"] == "it")


def compare(exe, folder, chart_path, replay, mods, trace=False):
    result = folder / replay.name.replace(".frames.", ".judge.")
    oracle("judge", chart_path, replay, *mods, *(["--trace"] if trace else []), "-o", result)
    return check(exe, folder, trace, "comparison.log")


def check(exe, folder, trace, log):
    env = dict(os.environ, OSU_JUDGE_DIR=str(folder), OSU_DIFF_MAPS=str(folder), OSU_JUDGE_FILTER="")
    env.pop("OSU_RS_ALLOW_SKIP", None)
    env.pop("OSU_DIFF_REQUIRE_INPUT", None)
    if trace:
        env["OSU_DIFF_REQUIRE_INPUT"] = "1"
    proc = subprocess.run([exe, "--exact", TEST, "golden_judge::generated_passes_equal_recorded_passes",
                           "--test-threads=1", "--nocapture"], env=env,
                          stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=120)
    (folder / log).write_text(proc.stdout, encoding="utf8")
    if proc.returncode == 0 and "1 of 1 judge files match" in proc.stdout and "2 passed" in proc.stdout:
        return None
    for line in proc.stdout.splitlines():
        if "FAIL " in line and "first mismatch: " in line:
            detail = line.split("first mismatch: ", 1)[1]
            return re.sub(r"\d+(?:\.\d+)?", "#", detail.split(": lazer ", 1)[0])
        if "generated play differs from lazer: " in line:
            return "generated " + line.split("differs from lazer: ", 1)[1].split(": lazer ", 1)[0]
        if "first difference at pass " in line:
            return "pass schedule"
    raise RuntimeError(proc.stdout[-1600:])


def run(exe, folder, name, seed, profile, codes, trace=False, collect=False):
    folder.mkdir(parents=True)
    path = folder / f"{name}.osu"
    if name == "generated":
        path.write_text(chart(seed), encoding="utf8")
    else:
        shutil.copyfile(ROOT / "reference/maps" / path.name, path)
    mods = [] if codes == "NM" else ["--mods", codes]
    auto = folder / f"{name}.{codes}.autoplay.json"
    replay = folder / f"{name}.{codes}.{profile}.frames.json"
    oracle("autoplay", path, *mods, "-o", auto)
    oracle("perturb", auto, "--map", path, *mods, "--profile", profile, "--seed", str(seed), "-o", replay)
    failure = compare(exe, folder, path, replay, mods, trace)
    if failure is None:
        print(f"PASS {folder}", flush=True)
        return
    if collect:
        print(f"FAIL {folder}: {failure}", flush=True)
        return failure
    reduced = folder / "reduced"
    reduced.mkdir()
    shutil.copyfile(path, reduced / path.name)
    shutil.copyfile(auto, reduced / auto.name)
    data = json.loads(replay.read_text())
    small = reduced / replay.name

    def reproduces(frames):
        small.write_text(json.dumps(dict(data, frames=frames)))
        return compare(exe, reduced, reduced / path.name, small, mods, trace) == failure

    minimal = shrink(data["frames"], reproduces)
    if not reproduces(minimal):
        raise RuntimeError(f"unstable mismatch in {folder}")
    raise SystemExit(f"Mismatch in {folder}, reduced to {len(minimal)} frames. See both comparison.log files.")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("out", type=Path)
    parser.add_argument("--first", type=int, default=2)
    parser.add_argument("--count", type=int, default=2)
    parser.add_argument("--maps", nargs="+", default=["generated", "catmull"])
    parser.add_argument("--profiles", nargs="+", default=["mixed"])
    parser.add_argument("--mods", nargs="+", default=["NM"])
    parser.add_argument("--trace", action="store_true", help="compare cursor, gameplay buttons and tracked sliders on every recorded update")
    parser.add_argument("--collect", action="store_true", help="finish all cases without shrinking, then fail if any comparison differed")
    parser.add_argument("--compare-only", action="store_true", help="recheck existing captures with the current Rust code, without recapturing or shrinking")
    args = parser.parse_args()
    out = args.out.resolve()
    if out.is_relative_to(ROOT / "reference") or args.count < 1 or args.first < 0:
        parser.error("choose a fresh output outside reference, a nonnegative seed and a positive count")
    os.chdir(ROOT)
    if not args.compare_only:
        subprocess.run(["dotnet", ORACLE, "--check-silence"], check=True, timeout=30)
    exe = binary()
    differences = []
    for seed in range(args.first, args.first + args.count):
        for name in args.maps:
            for profile in args.profiles:
                for mods in args.mods:
                    if not all(s.replace("_", "").replace("+", "").isalnum() for s in (name, profile, mods)):
                        parser.error("use plain map, profile and mod names")
                    folder = out / f"{seed}-{name}-{profile}-{mods}"
                    if args.compare_only:
                        result = folder / f"{name}.{mods}.{profile}.judge.json"
                        if not result.is_file():
                            raise FileNotFoundError(result)
                        failure = check(exe, folder, args.trace, "recheck.log")
                        print(f"FAIL {folder}: {failure}" if failure else f"PASS {folder}", flush=True)
                    else:
                        failure = run(exe, folder, name, seed, profile, mods, args.trace, args.collect)
                    if failure:
                        differences.append(folder)
    if differences:
        log = "recheck.log" if args.compare_only else "comparison.log"
        raise SystemExit(f"Comparison failed for {len(differences)} case(s). See {log} in each failed case.")


if __name__ == "__main__":
    # LazerPatch evicts other builds in its temp root. Another checkout must never
    # delete a runtimeconfig or a library in the middle of this run.
    with tempfile.TemporaryDirectory(prefix="osu-replay-") as scratch:
        os.environ.update(TEMP=scratch, TMP=scratch, TMPDIR=scratch)
        main()
