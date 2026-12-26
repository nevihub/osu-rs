"""Capture same-host Classic player frames with the pinned .NET oracle and a hidden GPU window."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
from capture_port import ROOT, fingerprint

HOSTS = {"darwin": ("macos", "Veldrid/Metal"), "win32": ("windows", "Veldrid/Direct3D11"),
         "linux": ("linux", "OpenGL")}
# Include a pre-hit frame to load the dump code before the first judgement. On a cold
# start lazer can exhaust its 10 ms catch-up budget there. Reject any such run below.
CASES = {
    "repeat": ("repeat_sliders", [2252, 2256, 2260, 2324, 2632, 2784, 3008, 3124, 3384, 3624, 3924]),
    "linear": ("linear", [5856, 6156, 6272, 6356, 6556, 6676, 6816, 6956]),
    "ticks": ("catmull", [6156, 6556, 6756, 6856, 6956, 7156]),
    "nopieces": ("linear", [5856, 6156, 6356, 6556, 6816]),
    "kiai": ("linear", [5856, 58556, 58816, 58896, 58916, 59016, 59116, 59156,
                         59216, 59256, 59316, 59456, 59556]),
    "spinner": ("spinner_heavy", [5100, 43900, 44156, 44256, 44800, 45556]),
    "oldspin": ("spinner_heavy", [5100, *range(43956, 44557, 40)]),
}
SKINS = {"nopieces": "no-slider-pieces", "oldspin": "old-spinner"}


def command(name, dotnet, oracle):
    chart, times = CASES[name]
    cmd = [dotnet, str(oracle), "ui-tree", "player", "--require-silent-audio", "--only-present", "--step-ms", "4",
           "--skin", "classic", "--size", "1920x1080", "--pixels", "--playfield-only",
           "--window", "hidden", "--map", str(ROOT / f"reference/maps/{chart}.osu"),
           "--times", ",".join(map(str, times))]
    if name in SKINS:
        cmd.extend(["--skin-folder", str(ROOT / ".assets/test-skins" / SKINS[name])])
    if name == "kiai":
        cmd.extend(["--setting", "StarFountains=off"])
    return cmd


def check(folder, name, renderer):
    path = folder / f"{name}.json"
    data = json.loads(path.read_bytes())
    frames = data["snapshots"]
    names = [f"{name}.t{t}.png" for t in CASES[name][1]]
    if (data.get("target") != "player" or data.get("skin") != "classic"
            or data.get("renderer") != renderer or data.get("size") != [1920, 1080]
            or data.get("step_ms") != 4 or not data.get("window", "").startswith("hidden")
            or [s["time"] for s in frames] != CASES[name][1] or [s["png"] for s in frames] != names):
        raise ValueError(f"Unexpected Classic capture or renderer in {path}")
    digests = {path.name: fingerprint(path)}
    for filename in names:
        blob = (folder / filename).read_bytes()
        if not blob.startswith(b"\x89PNG\r\n\x1a\n") or blob[16:24] != b"\0\0\x07\x80\0\0\x04\x38":
            raise ValueError(f"Expected a 1920x1080 PNG at {folder / filename}")
        digests[filename] = hashlib.sha256(blob).digest()
    return digests


def capture(name, cmd, output, renderer, verify, timeout):
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith("ORACLE_")}
    env.update(ORACLE_REQUIRE_CAUGHT_UP="1", ORACLE_HIDE_REPLAY_OVERLAY="1", ORACLE_TIMEOUT_S=str(timeout))
    print(f"{name}: capturing twice on {renderer}", flush=True)
    with tempfile.TemporaryDirectory(dir=output, prefix=".classic-") as tmp:
        first = None
        for attempt in range(1, 5):
            run = Path(tmp) / str(attempt)
            run.mkdir()
            proc = subprocess.run([*cmd, "-o", str(run / f"{name}.json")], cwd=ROOT, env=env,
                                  timeout=timeout + 30, capture_output=True)
            if proc.returncode:
                detail = (proc.stdout + proc.stderr).decode(errors="replace")
                if "frame-stability catch-up cut off" in detail:
                    print(detail.splitlines()[0], file=sys.stderr, flush=True)
                    continue
                raise ValueError(detail or f"Oracle exited with {proc.returncode}")
            actual = check(run, name, renderer)
            if first is None:
                first = actual
                continue
            if actual != first:
                raise ValueError(f"Non-repeatable output: {[f for f in first if first[f] != actual[f]]}")
            if verify:
                if check(output, name, renderer) != actual:
                    raise ValueError(f"Saved {name} capture differs")
            else:
                # Keep the raw oracle files. Publish the tree only after all its images.
                for filename in reversed(actual):
                    (run / filename).replace(output / filename)
            print(f"{name}: matched tree and {len(actual) - 1} identical PNGs", flush=True)
            return
        raise ValueError(f"{name}: fewer than two complete runs within the catch-up limit")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--oracle", type=Path, required=True, help="release build of lazer-oracle.dll")
    parser.add_argument("--dotnet", default="dotnet")
    parser.add_argument("--only", choices=CASES, action="append")
    parser.add_argument("--verify", action="store_true", help="compare against saved local captures")
    parser.add_argument("--timeout", type=int, default=600, help="maximum seconds per run")
    args = parser.parse_args()
    if sys.platform not in HOSTS or not args.oracle.is_file() or args.timeout <= 0:
        parser.error("Expected a desktop host, built oracle DLL and positive timeout")
    platform, renderer = HOSTS[sys.platform]
    output = ROOT / "reference/golden/ui" / f"legacy-native-{platform}"
    output.mkdir(exist_ok=True, parents=True)
    try:
        for name in args.only or CASES:
            capture(name, command(name, args.dotnet, args.oracle.resolve()), output, renderer,
                    args.verify, args.timeout)
    except (ValueError, OSError, KeyError, subprocess.SubprocessError) as exc:
        print(f"Capture failed: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
