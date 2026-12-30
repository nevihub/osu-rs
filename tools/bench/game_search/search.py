"""Compare reviewed workspace source replacements using a fixed headless probe or app driver."""
import argparse
import difflib
import filecmp
import hashlib
import json
import math
import os
from pathlib import Path
import shutil
import statistics
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
BUILTINS = {"judge": "osu-judge", "pp": "osu-pp", "stretch": "osu-stretch",
            "field": "osu-lazer", "offscreen": "osu-app"}


def source_path(root, path):
    parts = path.parts
    if (len(parts) < 4 or parts[0] != "crates" or parts[2] != "src" or ".." in parts
            or path.suffix != ".rs" or "tests" in parts or path.name == "tests.rs"
            or not (root / path).is_file() or (root / path).resolve() != root / path):
        raise ValueError(f"expected a regular crates/<package>/src/...rs file: {path}")
    return path


def replacements(paths, original, proposal):
    changes = {}
    for path in paths:
        file = proposal / path if proposal.is_dir() else proposal
        if not proposal.is_dir() and len(paths) != 1:
            raise ValueError("multi-file proposals require a directory")
        text = file.read_text(encoding="utf-8")
        if text.partition("#[cfg(test)]")[1:] != original[path].partition("#[cfg(test)]")[1:]:
            raise ValueError(f"changed inline tests in {path}")
        if text != original[path]:
            if not text.endswith("\n") or not original[path].endswith("\n"):
                raise ValueError("patch sources need a final newline")
            changes[path] = text
    if not changes:
        raise ValueError("unchanged proposal")
    return changes


def compare(measure, name, mode, count):
    pairs = []
    for i in range(count):
        order = [name, "original"] if i % 2 else ["original", name]
        pair = {key: float(measure(key, mode)) for key in order}
        if not all(math.isfinite(x) and x > 0 for x in pair.values()):
            raise ValueError("invalid measurement")
        pairs.append(pair)
    return dict(pairs=pairs, wins=sum(p[name] < p["original"] for p in pairs),
                reduction=statistics.median(1 - p[name] / p["original"] for p in pairs))


def select(results, measure, train_only):
    valid = [key for key, r in results.items() if "train" in r and r["train"]["reduction"] > 0]
    if train_only or not valid:
        return None
    best = max(valid, key=lambda key: results[key]["train"]["reduction"])
    try:
        test = results[best]["holdout"] = compare(measure, best, "holdout", 12)
        if test["wins"] >= 9 and test["reduction"] > 0:
            return best
    except (OSError, ValueError, subprocess.SubprocessError) as exc:
        results[best]["error"] = str(exc)
    return None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--target", choices=BUILTINS)
    mode.add_argument("--probe", type=Path, help="trusted Rust example")
    mode.add_argument("--driver", type=Path, help="trusted Python driver for a binary")
    parser.add_argument("--package")
    parser.add_argument("--binary")
    parser.add_argument("--unit", default="ms")
    parser.add_argument("--profile", choices=["fasttest", "release"], default="fasttest")
    parser.add_argument("--source", action="append", type=Path, default=[])
    parser.add_argument("--agent", action="append", type=Path, default=[])
    parser.add_argument("--train-only", action="store_true")
    args = parser.parse_args()
    if bool(args.agent) != bool(args.source):
        parser.error("provide --source and --agent together or neither for a baseline")
    package = BUILTINS.get(args.target, args.package)
    if not package or not package.startswith("osu-") or Path(package).name != package or not (ROOT / "crates" / package / "Cargo.toml").is_file():
        parser.error("choose a workspace --package")
    if bool(args.driver) != bool(args.binary) or (args.binary and Path(args.binary).name != args.binary):
        parser.error("--driver requires --binary and vice versa")
    if args.target == "offscreen":
        args.driver = HERE / "offscreen.py"
        args.binary = "osu-app"
    paths = [source_path(ROOT, path) for path in args.source]
    if any(not (ROOT / "crates" / p.parts[1] / "Cargo.toml").is_file() for p in paths):
        parser.error("unknown workspace crate")
    if args.target and (args.package or args.unit != "ms"):
        parser.error("built-in probes have a fixed package and measure milliseconds")
    state = ROOT / ".verify-state"
    state.mkdir(exist_ok=True)
    work = Path(tempfile.mkdtemp(dir=state, prefix="game-search-"))
    print(work, flush=True)
    files = ["Cargo.toml", "Cargo.lock", ".cargo/config.toml"]
    if package == "osu-app":
        files.append("docs/brand/logo.png")
    for file in files:
        (work / file).parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(ROOT / file, work / file)
    shutil.copytree(ROOT / "crates", work / "crates")
    original = {path: (work / path).read_text(encoding="utf-8") for path in paths}
    env = dict(os.environ, CARGO_TARGET_DIR=str(work / "target"), CARGO_NET_OFFLINE="true")
    env.pop("OSU_RS_ALLOW_SKIP", None)
    edges = "normal" if args.driver else "normal,dev"
    tree = subprocess.check_output(["cargo", "tree", "--locked", "--offline", "-p", package,
                                    "--prefix", "none", "--edges", edges], cwd=work, env=env,
                                   text=True, timeout=120)
    packages = {line.split()[0] for line in tree.splitlines() if line.strip()}
    if any(p.parts[1] not in packages for p in paths):
        parser.error("selected source crate is outside the benchmark dependency tree")
    binary = args.binary or "game_search_probe"
    driver = args.driver or args.probe or HERE / f"{args.target}.rs"
    if args.driver:
        harness = work / "driver.py"
    else:
        harness = work / "crates" / package / "examples" / (binary + ".rs")
        harness.parent.mkdir(exist_ok=True)
    if harness.exists():
        raise ValueError("probe would overwrite an existing file")
    shutil.copyfile(driver, harness)
    suffix = ".exe" if os.name == "nt" else ""
    programs = {}

    def build(name):
        with (work / f"{name}.log").open("w") as log:
            subprocess.run(["cargo", "build", "--locked", "--offline", "--profile", args.profile,
                            "-p", package, "--bin" if args.driver else "--example", binary],
                           cwd=work, env=env, stdout=log, stderr=log, timeout=1800, check=True)
        folder = work / "target" / args.profile
        exe = (folder if args.driver else folder / "examples") / (binary + suffix)
        programs[name] = work / (name + suffix)
        shutil.copy2(exe, programs[name])

    def measure(name, phase):
        cmd = [programs[name], phase, ROOT / "reference"]
        if args.driver:
            cmd = [sys.executable, "-I", harness, *cmd]
        with (work / f"{name}.log").open("ab") as log:
            data = subprocess.check_output(cmd, cwd=work, env=env, stderr=log, timeout=300)
        if not data.strip():
            raise ValueError("empty probe output")
        if phase == "check":
            return hashlib.sha256(data).hexdigest()
        value = float(data)
        if not math.isfinite(value) or value <= 0:
            raise ValueError("invalid measurement")
        return value

    build("original")
    expected = measure("original", "check")
    if expected != measure("original", "check"):
        raise ValueError("unstable baseline output")
    results = {}
    report = dict(package=package, binary=binary, profile=args.profile, unit=args.unit,
                  harness=driver.name, harness_sha256=hashlib.sha256(harness.read_bytes()).hexdigest(),
                  baseline={p.as_posix(): hashlib.sha256(s.encode()).hexdigest() for p, s in original.items()},
                  signature=expected, train_only=args.train_only, candidates=results)
    if not args.agent:
        report["train"] = [measure("original", "train") for _ in range(3)]
        print("Baseline", report["train"], args.unit)
    for i, proposal in enumerate(args.agent, 1):
        name = f"agent{i}"
        record = results[name] = {}
        try:
            changes = replacements(paths, original, proposal)
            diff = ""
            for p, text in changes.items():
                diff += "".join(difflib.unified_diff(original[p].splitlines(True), text.splitlines(True),
                                                    "a/" + p.as_posix(), "b/" + p.as_posix()))
                (work / p).write_text(text, encoding="utf-8")
            (work / f"{name}.diff").write_text(diff, encoding="utf-8", newline="\n")
            record["diff_sha256"] = hashlib.sha256(diff.encode()).hexdigest()
            build(name)
            if filecmp.cmp(programs[name], programs["original"], shallow=False):
                raise ValueError("identical executable")
            record["signature"] = measure(name, "check")
            if record["signature"] != expected:
                raise ValueError("output mismatch")
            record["train"] = compare(measure, name, "train", 6)
            print(name, record["train"]["reduction"], flush=True)
        except (OSError, ValueError, subprocess.SubprocessError) as exc:
            record["error"] = str(exc)
            print(name, "rejected", exc, flush=True)
        finally:
            for p, source in original.items():
                (work / p).write_text(source, encoding="utf-8")
    winner = report["winner"] = select(results, measure, args.train_only)
    (work / "results.json").write_text(json.dumps(report, indent=2))
    if winner:
        shutil.copyfile(work / f"{winner}.diff", work / "candidate.patch")
        print(winner, "holdout", results[winner]["holdout"]["reduction"])
    elif results and not any("train" in r for r in results.values()):
        raise SystemExit("all proposals rejected")
    else:
        print("No patch emitted.")


if __name__ == "__main__":
    main()
