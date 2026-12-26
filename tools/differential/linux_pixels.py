"""Run the existing pixel tests against fresh, isolated Linux lazer captures."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
LINEAR = "--map reference/maps/linear.osu"
SPINNER = "--map reference/maps/spinner_heavy.osu"
HD = "1920x1080"


def cases():
    yield "ui/intro-px/circles/circles", "intro-circles", "1000,2000,3352"
    yield "intro-px-late/circles/circles", "intro-circles", "2700,2800,2900,3000"
    yield "ui/intro-px/welcome/welcome", "intro-welcome", "500,1500,2000"
    yield "intro-vis/welcome-vis/welcome-vis", "intro-welcome-vis", "500,1000,1500,2000"
    yield "ui/settings-iso/1080/settings", "settings", "1500,3000"
    for name, mods in (("nm", ""), ("hddt", "HD+DT"), ("unranked", "HR+RX"),
                       ("overflow", "NF+HD+HR+FL+DT+SD"), ("speed", "DT:SpeedChange=1.25+HD"),
                       ("da1", "DA:CircleSize=6")):
        flags = f"--mods {mods}" if mods else ""
        yield f"ui/song-select-footer-iso/{name}/footer", f"song-select-footer {LINEAR} {flags}", "0,300,600,1000,3000"
    for name, step in (("ref", ""), ("ref-offset", "--offset-step 3@900")):
        yield f"ui/player-loader/{name}-iso/player-loader", f"player-loader {LINEAR} --reference-score 205:8 {step}", "0,100,500,1000"
    loader = f"player-loader {LINEAR} --window-inactive --freeze-player-load"
    yield "loader-px/a/player-loader", loader, "200,400,700,1000,1500,2000,3000"
    yield "loader-px/b/player-loader", loader + " --window-active-at 2500", "2400,2600,2800,3000,3200"
    results = f"results {LINEAR} --results-flair"
    yield "results-px/a/results", results, "100,300,600,800,1000,1500,2000,2800,3000,3500,4500", "1280x720"
    yield "results-px/c/results", results, "760,780,800,820,840,860,880,900,952,1000,1100", "1280x720"
    for suffix, size in (("", HD), ("720", "1280x720")):
        yield f"ui/events{suffix}-iso/pause-events", f"pause-menu {LINEAR} --script tools/lazer-oracle/scripts/pause-events.json", "0,400,800,1000,1400,2000,2600,3600", size


def capture(oracle, golden, name, command, times, size=HD, *, atlas="atlas.jsonl", extra=None):
    base = golden / name
    base.parent.mkdir(parents=True, exist_ok=True)
    env = dict(os.environ, ORACLE_ISOLATE="1", ORACLE_TIMEOUT_S="1150", ORACLE_ATLAS_LOG=str(base.parent / atlas),
               SDL_AUDIO_DRIVER="dummy", ORACLE_HIDE_REPLAY_OVERLAY="0")
    env.update(extra or {})
    args = [oracle, "ui-tree", *command.split(), "--require-silent-audio", "--size", size, "--times", times,
            "--pixels", "--renderer", "vulkan", "--window", "hidden", "-o", f"{base}.json"]
    print("Capturing", name, flush=True)
    subprocess.run(args, cwd=ROOT, env=env, check=True, timeout=1200)
    doc = json.loads(base.with_suffix(".json").read_text())
    if doc["renderer"] != "Veldrid/Vulkan" or doc["window"] != f"hidden, client {size}":
        raise ValueError(f"wrong renderer or window for {name}")
    for t in times.split(","):
        with Image.open(f"{base}.t{t}.png") as image:
            if image.size != tuple(map(int, size.split("x"))):
                raise ValueError(f"wrong frame size for {name} at {t}")
            image.verify()


def prepare(dest):
    dest.mkdir(parents=True, exist_ok=False)
    (dest / "crates/osu-lazer").mkdir(parents=True)
    (dest / "crates/osu-app").mkdir()
    (dest / "reference/golden").mkdir(parents=True)
    for path in (".assets", "tools", "reference/maps", "reference/upstream"):
        (dest / path).symlink_to(ROOT / path, target_is_directory=True)


def gameplay(oracle, golden):
    # Reuse replay inputs and snapshot timings only. All PNGs come from this run.
    (golden / "ui/hud").mkdir(parents=True)
    for name in ("linear", "spinner_heavy"):
        path = f"{name}.NM.autoplay.json"
        (golden / path).symlink_to(ROOT / "reference/golden" / path)
    for skin in ("argon", "classic", "triangles", "break"):
        is_break = skin == "break"
        title = "spinner-argon" if is_break else f"linear-{skin}"
        filename = title + "-1080.json"
        (golden / "ui/hud" / filename).symlink_to(ROOT / "reference/golden/ui/hud" / filename)
        flags = SPINNER + " --skin argon" if is_break else LINEAR + " --skin " + skin
        times = "82200,83000,90000,96500" if is_break else "1000,2000,6300,6500,6700,9000,15000,30000"
        capture(oracle, golden, "ui/hud-only/" + title + "-1080", f"player {flags} --only-present --hud-only",
                times, atlas="atlas.jsonl" if skin == "argon" else f"atlas-{skin}.jsonl",
                extra={"ORACLE_ISOLATE": "0", "ORACLE_HIDE_REPLAY_OVERLAY": str(int(skin == "classic"))})
    for skin in ("argon", "triangles"):
        # 44956 catches the centre icon crossing two pixel edges during rotation.
        times = "43900,44156,44256,44356,44556,44800," + ("44956," if skin == "triangles" else "") + "45056,45300,45556"
        capture(oracle, golden, f"ui/spinner-glow-{skin}-a/spinner_heavy",
                f"player {SPINNER} --skin {skin} --only-present --playfield-only",
                times, extra={"ORACLE_ISOLATE": "0"})
    capture(oracle, golden, "ui/break-fl-pixels/spinner_heavy",
            f"player {SPINNER} --mods FL --only-present --playfield-only",
            "83256,90256,96856,96956,97156,97256,97356,97456,97656,98656", extra={"ORACLE_ISOLATE": "0"})


def backgrounds(oracle, golden):
    for suffix, size in (("", HD), ("-768", "1366x768"), ("-big/1080", HD), ("-big/768", "1366x768")):
        folder = "ui/background-blur" + suffix
        path = golden / folder / "picture.png"
        path.parent.mkdir(parents=True)
        path.symlink_to(ROOT / "reference/golden" / folder / "picture.png")
        for sigma in ("0", "10", "15", "20"):
            capture(oracle, golden, f"{folder}/blur{sigma}", "background", "300", size,
                    atlas=f"atlas-{sigma}.jsonl", extra={"ORACLE_BG_TEXTURE": str(path), "ORACLE_BG_BLUR": sigma,
                                                       "ORACLE_BG_COLOUR": "0.9", "ORACLE_ISOLATE": "0"})


def device():
    summary = subprocess.check_output(["vulkaninfo", "--summary"], text=True)
    keys = {"deviceName", "deviceUUID", "driverVersion", "driverInfo"}
    info = {}
    for line in summary.splitlines():
        key, _, value = line.partition("=")
        key = key.strip()
        if key in keys:
            if key in info:
                raise RuntimeError("select one Vulkan device using VK_DRIVER_FILES")
            info[key] = value.strip()
    if not {"deviceUUID", "driverVersion"} <= info.keys():
        raise RuntimeError("could not identify the Vulkan device and driver")
    return info


def inventory(dest, group):
    golden = dest / "reference/golden"
    files = {}
    version = next(line.split()[-1] for line in (ROOT / "reference/upstream.lock").read_text().splitlines()
                   if line.startswith("ppy.osu.Game (NuGet"))
    dumps = 0
    for path in sorted(golden.rglob("*")):
        if not path.is_file():
            continue
        data = path.read_bytes()
        if path.suffix == ".json" and not path.is_symlink():
            doc = json.loads(data)
            if doc["renderer"] != "Veldrid/Vulkan" or doc["lazer_version"] != version:
                raise ValueError(f"unexpected reference in {path}")
            for snap in doc["snapshots"]:
                frame = path.parent / snap["png"]
                if not frame.is_file() or frame.is_symlink():
                    raise ValueError(f"missing local capture {frame}")
            dumps += 1
        files[str(path.relative_to(golden))] = hashlib.sha256(data).hexdigest()
    if dumps != {"ui": 19, "gameplay": 7, "background": 16}[group]:
        raise ValueError(f"incomplete {group} capture ({dumps} dumps)")
    return {"device": device(), "group": group, "sha256": files}


def compare(dest, group):
    """Use the same Rust test binaries and tolerances, with a private fixture root."""
    if not (ROOT / ".assets/lazer/Fonts.Torus.Torus-Light.bin").is_file():
        raise FileNotFoundError("missing lazer assets")
    package = "osu-app" if group == "background" else "osu-lazer"
    targets = ["--lib"] if group == "background" else ["--test", "it", "--test", "no_alloc"]
    cmd = ["cargo", "test", "--locked", "--profile", "fasttest", "-p", package, *targets,
           "--no-run", "--message-format=json-render-diagnostics"]
    build = subprocess.run(cmd, cwd=ROOT, check=True, stdout=subprocess.PIPE, text=True)
    tests = []
    for line in build.stdout.splitlines():
        item = json.loads(line)
        if not item.get("executable") or not item["profile"]["test"]:
            continue
        binary = item["executable"]
        listing = subprocess.check_output([binary, "--ignored", "--list"], text=True)
        for row in listing.splitlines():
            if not row.endswith(": test"):
                continue
            name = row.removesuffix(": test")
            module = name.partition("::")[0]
            if group == "background":
                include = name == "lazer_select::tests::the_background_matches_lazers_blurred_background"
            elif group == "gameplay":
                include = module in {"hud_pixels", "spinner_glow_pixels", "mods_playfield"}
            else:
                include = module in {"intro_pixels", "song_select_footer", "settings_pixels", "pause_slice",
                                     "results_pixels", "player_loader_pixels", "player_loader_inactive_pixels"}
            if include:
                tests.append((binary, name))
    expected = {"ui": 19, "gameplay": 9, "background": 1}[group]
    if len(tests) != expected:
        raise RuntimeError(f"discovered {len(tests)} tests, expected {expected}")
    env = dict(os.environ, CARGO_MANIFEST_DIR=str(dest / "crates" / package), OSU_RS_ALLOW_SKIP="0")
    env.pop("OSU_RS_INTRO_PX_DIR", None)
    failures = []
    for binary, name in tests:
        run = subprocess.run([binary, "--ignored", "--exact", name, "--nocapture"], cwd=dest,
                             env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        if run.returncode or "1 passed" not in run.stdout or "SKIPPED:" in run.stdout:
            failures.append(name)
            print(run.stdout, flush=True)
        else:
            print("PASS", name, flush=True)
    print(f"{len(tests) - len(failures)}/{len(tests)} passed", flush=True)
    if failures:
        raise SystemExit("Failed: " + ", ".join(failures))


def main():
    if sys.platform != "linux":
        raise SystemExit("requires a Linux Vulkan host")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("oracle", type=Path)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--group", choices=("ui", "gameplay", "background"), default="ui")
    parser.add_argument("--compare-only", action="store_true", help="reuse a completed capture on this host")
    args = parser.parse_args()
    dest = args.destination.resolve()
    marker = dest / "linux-captures.json"
    if args.compare_only:
        if json.loads(marker.read_text()) != inventory(dest, args.group):
            raise SystemExit("Linux device, driver or reference files changed. Capture in a new folder.")
        compare(dest, args.group)
        return
    before = device()
    prepare(dest)
    oracle = args.oracle.resolve()
    golden = dest / "reference/golden"
    if args.group == "gameplay":
        (dest / "crates/osu-lazer/check").symlink_to(ROOT / "crates/osu-lazer/check", target_is_directory=True)
        gameplay(oracle, golden)
    elif args.group == "background":
        backgrounds(oracle, golden)
    else:
        for case in cases():
            capture(oracle, golden, *case)
    manifest = inventory(dest, args.group)
    if before != manifest["device"]:
        raise RuntimeError("Vulkan device changed during capture")
    marker.write_text(json.dumps(manifest, indent=2) + "\n")
    compare(dest, args.group)


if __name__ == "__main__":
    main()
