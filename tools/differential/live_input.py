"""Check Pure's live input path against real, simulated-device, headless lazer plays."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
ORACLE = ROOT / "tools/lazer-oracle/bin/Release/net10.0/lazer-oracle.dll"
TEST = "app::live_input_tests::"
RATES = (240, 576, 1000)


def capture(out, scratch):
    # Isolate LazerPatch's build cache from other active captures.
    env = dict(os.environ, TEMP=scratch, TMP=scratch, TMPDIR=scratch)
    subprocess.run(["dotnet", ORACLE, "--check-silence"], check=True, timeout=30, env=env)
    reports = json.loads((HERE / "live-reports.json").read_text())
    for hz in RATES:
        script = out / f"{hz}.json"
        script.write_text(json.dumps(dict(step=1000 / hz, end=4240, reports=reports)))
        for mods in ("NM", "ST"):
            name = f"{hz}-{mods}"
            subprocess.run(["dotnet", ORACLE, "live-input", HERE / "live.osu", script, "--mods", mods,
                            "--require-silent-audio", "-o", out / f"{name}.json"], check=True, timeout=90, env=env)


def verify_identity(out):
    # A compare-only rerun must use this map and the pinned NuGet version.
    # Rust also checks the full device script, mod names and clock step for every file.
    md5 = hashlib.md5((HERE / "live.osu").read_bytes(), usedforsecurity=False).hexdigest()
    pin = next(line.split()[-1] for line in (ROOT / "reference/upstream.lock").read_text().splitlines()
               if line.startswith("ppy.osu.Game "))
    for hz in RATES:
        for mods in ("NM", "ST"):
            path = out / f"{hz}-{mods}.json"
            data = json.loads(path.read_bytes())
            if (data.get("schema"), data.get("lazer_version"), data.get("map_md5")) != (1, pin, md5):
                raise ValueError(f"{path.name} is stale or belongs to another map or lazer version")


def compare(out):
    verify_identity(out)
    env = dict(os.environ, OSU_DIFF_LIVE=str(out))
    env.pop("OSU_RS_ALLOW_SKIP", None)
    proc = subprocess.run(["cargo", "nextest", "run", "--locked", "--cargo-profile", "fasttest",
                           "-p", "osu-app", "--lib", "--no-capture", TEST], env=env, cwd=ROOT,
                          stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    (out / "comparison.log").write_text(proc.stdout, encoding="utf8")
    print(proc.stdout)
    if proc.returncode or "6 headless live cases matched" not in proc.stdout:
        raise SystemExit("Live input comparison failed or did not run. See comparison.log.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--compare-only", action="store_true", help="reuse this run's private captures for a Rust recheck")
    args = parser.parse_args()
    out = args.out.resolve()
    if out.is_relative_to(ROOT):
        parser.error("use a private folder outside the checkout")
    if not args.compare_only:
        out.mkdir(parents=True)
        with tempfile.TemporaryDirectory(prefix="osu-live-") as scratch:
            capture(out, scratch)
    compare(out)


if __name__ == "__main__":
    main()
