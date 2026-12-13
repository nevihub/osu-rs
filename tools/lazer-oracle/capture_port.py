"""Capture the offline port probes with the pinned headless .NET oracle."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
FLASH_TIMES = ("0,4,8,16,32,64,96,100,104,108,116,196,200,204,208,216,296,300,304,400,500,"
               "544,548,600,700,704,800,900,996,1000,1004,1100,1200,1300,1804,1900,2000")
# The first break spans 81632..96968 in map ms. Player clock starts at -256 ms.
BLINDS_TIMES = ("80256,81384,81388,81392,81488,81640,81888,82136,82384,82388,82488,89756,97220,97224,"
                "97472,97476,97576,97876,98276,98380,98676,98976,99276,99576,99972,99976,100256")
SIDEBAR_Y = (161.71875, 226.40625, 291.09375, 349.3125, 407.53125, 472.21875, 536.90625)
GROUPS = ("metadata", "random", "screenshots", "clock", "frame-sync", "flashlight", "blinds", "audio", "clicks", "blur", "collections", "panels", "statistics", "scroll", "scores", "deletion", "music", "hitsounds", "backgrounds", "particles", "settings")


def sample_set(folder):
    """The source .osu is checked in. Its tiny silent WAVs stand in for local map assets."""
    import wave
    folder.mkdir()
    path = folder / "sounds.osu"
    path.write_bytes((HERE / "scripts/beatmap-hitsounds.osu").read_bytes().replace(b"\r\n", b"\n"))
    for name in ("normal-hitnormal", "normal-hitnormal2", "soft-hitwhistle2", "custom", "drum-hitclap"):
        with wave.open(str(folder / (name + ".wav")), "wb") as f:
            f.setparams((1, 2, 44100, 0, "NONE", ""))
            f.writeframes(bytes(4410))
    return path


def probes(scratch):
    yield "metadata", "metadata-language/metadata-language.json", ["metadata-language"]
    yield "random", "song-select-probe/random-selection.json", ["random-selection"]
    yield "panels", "results-panels/results.json", [
        "ui-tree", "results", "--map", str(ROOT / "reference/maps/linear.osu"),
        "--size", "1280x720", "--step-ms", "4", "--results-flair", "--results-panels",
        "--times", "1400,1496,1500,1504,1508,1520,1540,1580,1620,1660,1700,1720,1760,1800,1840,1900,2000,2120,2300,2500,3000",
        "--script", str(HERE / "scripts/results-panels.json")]
    yield "scores", "ui/score-refresh/scores.json", [
        "ui-tree", "song-select", "--scores", "3", "--score-refresh", "--size", "1920x1080",
        "--step-ms", "4", "--map", str(ROOT / "reference/maps/linear.osu"), "--max-depth", "0",
        "--times", "1496,1500,1504,1516,1520,1524,1536,1540,1552,1596,1616,1620,1624,1640,1644,1660,1664,1696,1700,1704,1728,1732,1756,1760,1764,1812,1852,1900,1948,2000,2032,2060,2064,2100"]
    maps = ROOT / "reference/maps"
    for name, others in (("single", ()), ("three", ("catmull", "repeat_sliders")),
                         ("five", ("catmull", "repeat_sliders", "stacks", "multi_bpm"))):
        args = ["ui-tree", "song-select", "--music-navigation", "--size", "1920x1080",
                "--step-ms", "4", "--times", "1000", "--max-depth", "0",
                "--map", str(maps / "linear.osu")]
        if others:
            args.extend(["--import-maps", ",".join(str(maps / (s + ".osu")) for s in others)])
        yield "music", f"ui/music-navigation/{name}.json", args
    yield "deletion", "ui/set-deletion/delete.json", [
        "ui-tree", "song-select", "--set-deletion", "--size", "1920x1080", "--step-ms", "4",
        "--map", str(maps / "linear.osu"), "--import-maps", f"{maps / 'catmull.osu'},{maps / 'repeat_sliders.osu'}",
        "--times", "1900,2600,3400,3600,3896,4000,5100,5596,5600,8800",
        "--script", str(HERE / "scripts/set-deletion.json")]
    thumb = HERE / "scripts/scroll-thumb.json"
    times = {0, 100, 300, 400, 2136}
    for event in json.loads(thumb.read_text(encoding="utf-8"))["events"]:
        times.update(event["t"] + delta for delta in (-4, 0, 4))
    yield "scroll", "ui/scroll-thumb/scroll.json", [
        "ui-tree", "scroll-thumb", "--size", "2048x1152", "--step-ms", "4",
        "--script", str(thumb), "--times", ",".join(map(str, sorted(times)))]
    yield "statistics", "results-statistics/catmull.json", [
        "ui-tree", "results", "--map", str(ROOT / "reference/maps/catmull.osu"),
        "--size", "1920x1080", "--step-ms", "4", "--hit-events", "--results-stats",
        "--script", str(HERE / "scripts/results-stats.json"),
        "--times", "1496,1500,1504,1508,1512,1520,1552,1600,1680,1756,1808,1852,1900,2000,2400,5000"]
    yield "collections", "results-collections/results.json", [
        "ui-tree", "results", "--map", str(ROOT / "reference/maps/linear.osu"),
        "--collections", "3", "--script", str(HERE / "scripts/results-collections.json"),
        "--size", "1280x720", "--step-ms", "20", "--times", "1400,2080,3000,4000,4600,5360", "--only-present"]
    chart = sample_set(scratch / "sample-set")
    for label, settings in (("on", "BeatmapHitsounds=on"), ("off", "BeatmapHitsounds=off"),
                            ("audio-only", "BeatmapHitsounds=on,BeatmapSkins=off,BeatmapColours=off")):
        yield "hitsounds", f"beatmap-hitsounds/{label}.json", [
            "ui-tree", "player", "--skin", "classic", "--map", str(chart), "--set-folder", str(chart.parent),
            "--size", "1280x720", "--step-ms", "4", "--setting", settings, "--trace", "--max-depth", "0",
            "--times", "2256,2756,3256,3756,4256,4756,5256"]
    # Leave gaps across activations, then change direction and send multiple
    # moves in one update. The captured script contains every input in order.
    bursts = scratch / "cursor-bursts.json"
    moves = [dict(t=4*n, type="move", x=440 + abs((7*n + 31*i) % 2080 - 1040),
                  y=260 + abs((3*n + 13*i) % 1120 - 560))
             for n in range(801) if 21 <= n % 100 < 71
             for i in range(3 if n % 25 == 0 else 1)]
    bursts.write_text(json.dumps(dict(schema=1, events=moves)), encoding="utf-8")
    for name, script in (("cursor-particles", HERE / "scripts/cursor-particles.json"), ("bursts", bursts)):
        yield "particles", f"cursor-particles/{name}.json", [
            "ui-tree", "cursor-particles", "--skin", "classic", "--step-ms", "4",
            "--times", ",".join(str(i * 100) for i in range(33)), "--script", str(script)]
    yield "particles", "cursor-particles/kiai-gameplay.json", [
        "ui-tree", "player", "--skin", "classic", "--step-ms", "4", "--size", "1920x1080",
        "--only-present", "--playfield-only", "--map", str(ROOT / "reference/maps/linear.osu"),
        "--setting", "StarFountains=off", "--times",
        ",".join(map(str, [*range(58768, 58824, 4), 58916, 59016, 59116, 59216, 59316, 59456, 59556]))]
    yield "backgrounds", "menu-backgrounds/choices.json", ["menu-backgrounds"]
    yield "screenshots", "screenshots/screenshots.json", ["screenshots"]
    yield "clock", "clock-offsets/clock-offsets.json", ["clock-offsets"]
    yield "frame-sync", "frame-sync/limits.json", ["frame-sync"]
    view = ["--size", "1920x1080", "--step-ms", "4", "--times"]
    yield "flashlight", "ui/flashlight/flashlight.json", [
        "ui-tree", "flashlight", *view, FLASH_TIMES, "--script", str(HERE / "scripts/flashlight.json")]
    yield "blinds", "ui/break-bl/spinner_heavy.json", [
        "ui-tree", "player", "--map", "reference/maps/spinner_heavy.osu", "--mods", "BL", *view, BLINDS_TIMES]
    yield "audio", "inactive-volume/inactive-volume.json", ["inactive-volume"]
    yield "audio", "overlays/gameplay-wheel.json", ["gameplay-wheel"]
    yield "clicks", "overlays/gameplay-clicks.json", ["gameplay-clicks"]
    yield "blur", "overlays/gameplay-blur.json", ["gameplay-blur"]
    yield "audio", "overlays/audio-gains.json", ["audio-gains"]
    yield "audio", "overlays/menu-voice.json", ["menu-voice"]
    yield "settings", "settings-b/settings-b.json", ["settings-b"]
    panel = ["ui-tree", "settings", "--only-present", *view, "1500,3000"]
    yield "settings", "ui/settings/settings-sections.json", panel
    for i, y in enumerate(SIDEBAR_Y, 2):
        script = scratch / f"click-{i}.json"
        script.write_text(json.dumps({"events": [
            dict(t=100, type="move", x=119.5, y=y), dict(t=200, type="click", button="left"),
        ]}), encoding="utf-8")
        yield "settings", f"ui/settings/settings-sections-{i}.json", [*panel, "--script", str(script)]


def fingerprint(path, *, compare_saved=False):
    """Require a repeat of the entire run before comparing it to a previous session."""
    data = json.loads(path.read_bytes())
    if data.get("schema") != 1 or not data.get("lazer_version"):
        raise ValueError(f"Missing oracle metadata in {path}")
    data.pop("wall_ms", None)
    for snap in data.get("snapshots", []):
        snap.pop("host_time", None)
    if compare_saved and path.parent.name == "beatmap-hitsounds" and data.get("target") == "player":
        # The first drain tick can leave 0.9999999993982326 or 1 at the first hit.
        # Keep the pair comparison exact. Only the two near-full health readings
        # at that instant are interchangeable between sessions.
        first = data["snapshots"][0]
        if first["time"] == 2256:
            player = first["player"]
            hp = player["health"]
            if 1 - 1e-9 < hp <= 1 and player["failing_layer"]["current"] == hp:
                player["health"] = player["failing_layer"]["current"] = 1
    if data.get("target") == "results" and all("collections" in s for s in data["snapshots"]):
        # The avatar and background score calculations use wall time. Require
        # identical complete button and popover trees, real Realm memberships
        # and injected inputs. Keep the raw file unchanged on disk.
        for snap in data["snapshots"]:
            roots = [n["path"] for n in snap["nodes"] if n["type"] in ("CollectionButton", "CollectionPopover")]
            snap["nodes"] = [n for n in snap["nodes"]
                             if any(n["path"] == r or n["path"].startswith(r + ".") for r in roots)]
            snap.pop("node_count", None)
        data["trace"] = [e for e in data.get("trace", []) if e["kind"] == "input"]
    if compare_saved and data.get("target") == "settings" and "trace" in data:
        # The search box can claim focus one tick later, which also shifts the
        # random hover/click pitches. The first scripted input is at 100 ms.
        data["trace"] = [e for e in data["trace"] if not (
            e["t"] < 100 and e.get("event") in ("focus", "focus_lost")
            and e["drawable"]["type"] in ("OracleSettingsPanel", "SettingsSearchTextBox"))]
        for e in data["trace"]:
            if e["kind"] == "sample" and e["name"] in ("UI/button-sidebar-hover", "UI/button-sidebar-select", "UI/cursor-tap"):
                e.pop("frequency", None)
    return hashlib.sha256(json.dumps(data, sort_keys=True, allow_nan=False).encode()).digest()


def repeat(scratch, rel, command, env):
    # Startup focus can vary in the stepped host. Require two matching *whole* traces.
    seen = {}
    tries = 8 if command[2:4] == ["ui-tree", "settings"] else 4 if rel.startswith("beatmap-hitsounds/") else 2
    for attempt in range(1, tries + 1):
        out = scratch / str(attempt) / rel
        out.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run([*command, "-o", str(out)], cwd=ROOT, env=env, check=True, timeout=120)
        key = fingerprint(out)
        if key in seen:
            print(f"{rel} matched on runs {seen[key]} and {attempt}", flush=True)
            return out
        seen[key] = attempt
    raise ValueError(f"Different answers for {rel} on all {attempt} runs")


def capture(oracle, dotnet, output, groups, verify):
    if not oracle.is_file():
        raise ValueError(f"Missing built oracle {oracle}")
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith("ORACLE_")}
    output = output.resolve()
    if not verify:
        output.mkdir(parents=True, exist_ok=True)
    # Capture the entire requested set before replacing any local fixtures. Keeping
    # scratch on the output volume allows each unmodified file to be renamed atomically.
    with tempfile.TemporaryDirectory(dir=None if verify else output, prefix="port-oracle-") as tmp:
        scratch = Path(tmp)
        files = {}
        for group, rel, args in probes(scratch):
            if group in groups:
                run_env = dict(env, ORACLE_CURSOR_PARTICLES="1") if rel.endswith("/kiai-gameplay.json") else env
                files[rel] = repeat(scratch, rel, [dotnet, str(oracle.resolve()), *args], run_env)
        if verify:
            changed = [rel for rel, src in files.items()
                       if not (output / rel).is_file()
                       or fingerprint(src, compare_saved=True) != fingerprint(output / rel, compare_saved=True)]
            if changed:
                raise ValueError("Missing or different captures: " + ", ".join(changed))
        else:
            for rel, src in files.items():
                (output / rel).parent.mkdir(parents=True, exist_ok=True)
                src.replace(output / rel)
        print(f"{len(files)} files {'verified' if verify else 'written'} in {output}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--oracle", required=True, type=Path, help="built lazer-oracle.dll")
    parser.add_argument("--dotnet", default="dotnet", help="path to the dotnet executable")
    parser.add_argument("--output", type=Path, default=ROOT / "reference/golden")
    parser.add_argument("--only", action="append", choices=GROUPS, help="restrict groups (repeatable)")
    parser.add_argument("--verify", action="store_true", help="compare with existing files without writing them")
    args = parser.parse_args()
    try:
        capture(args.oracle, args.dotnet, args.output, args.only or GROUPS, args.verify)
    except (ValueError, OSError, subprocess.SubprocessError) as exc:
        print(exc, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
