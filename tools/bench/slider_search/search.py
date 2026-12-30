"""Profile map loading or compare reviewed osu-core implementations."""
import argparse
import difflib
import hashlib
import json
import math
import os
from pathlib import Path
import shutil
import statistics
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
MAPS = ROOT / "reference/maps"
SOURCE = Path("crates/osu-core/src/approx.rs")
MARK = "    let mut degree = degree.min(control_points.len() as i32 - 1);"
TARGETS = {"sliders": "approx", "decode": "legacy", "build": "beatmap",
           "storyboard": "storyboard_start", "stacking": "stacking",
           "samples": "samples", "timing": "timing"}
STAGES = ("read", "decode", "build", "storyboard")


def instrument(source):
    # Only the disposable profiling build contains timers.
    points = ("mods.check()?;", "let legacy = legacy::decode(raw).map_err(Error::Unsupported)?;",
              "let mut map = build(legacy, mods);",
              "map.metadata.storyboard_start = crate::storyboard_start::earliest_event_time(osu_file, None);")
    for i, point in enumerate(points):
        if source.count(point) != 1:
            raise ValueError(f"review profiler insertion point: {point}")
        source = source.replace(point, f"let t{i} = std::time::Instant::now();\n    " + point)
    return source.replace(points[-1], points[-1] + """
    let t4 = std::time::Instant::now();
    eprintln!("{} {} {} {}", (t1-t0).as_nanos(), (t2-t1).as_nanos(),
              (t3-t2).as_nanos(), (t4-t3).as_nanos());""")


def profile_report(lines):
    rows = [list(map(int, line.split())) for line in lines.splitlines()]
    if len(rows) != 61 or any(len(row) != len(STAGES) for row in rows):
        raise ValueError("expected one warmup and 60 timed loads")
    times = {key: statistics.median(column) / 1e6
             for key, column in zip(STAGES, zip(*rows[1:]))}
    largest = max(times, key=times.get)
    return dict(median_ms=times, largest=largest, target="decode" if largest == "read" else largest)


def variant(original, sizes):
    if not sizes:
        return original
    if original.count(MARK) != 1:
        raise ValueError("review the B-spline insertion point")
    body = []
    for n in sizes:
        if n == 2:
            body.append("    if control_points.len() == 2 { return control_points.to_vec(); }")
        else:
            body.append(f"""    if control_points.len() == {n} && degree >= {n - 1} {{
        return fixed_bezier::<{n}, {2*n}>(control_points.try_into().unwrap());
    }}""")
    code = original.replace(MARK, "\n".join(body) + "\n" + MARK)
    if any(n > 2 for n in sizes):
        where = code.index("#[cfg(test)]")
        code = code[:where] + (HERE / "fixed.rs").read_text() + "\n" + code[where:]
    return code


def proposal(path, original):
    source = path.read_text(encoding="utf-8")
    marker = "#[cfg(test)]"
    if source == original or source.partition(marker)[1:] != original.partition(marker)[1:]:
        raise ValueError(f"{path}: expected a changed implementation with unchanged tests")
    return source


def run(agents=(), train_only=False, target="sliders", profile=False):
    if profile and (agents or train_only or target != "sliders"):
        raise ValueError("run profiling separately from candidate evaluation")
    if not agents and target != "sliders":
        raise ValueError("non-slider targets require --agent")
    file = SOURCE.with_name(TARGETS["build" if profile else target] + ".rs")
    state = ROOT / ".verify-state"
    state.mkdir(exist_ok=True)
    work = Path(tempfile.mkdtemp(dir=state, prefix="slider-search-"))
    print(work, flush=True)
    core = work / "crates/osu-core"
    shutil.copytree(ROOT / "crates/osu-core", core)
    (core / "examples").mkdir(exist_ok=True)
    shutil.copyfile(HERE / "probe.rs", core / "examples/probe.rs")
    manifest = (ROOT / "Cargo.toml").read_text()
    members = next(line for line in manifest.splitlines() if line.startswith("members = "))
    (work / "Cargo.toml").write_text(manifest.replace(members, 'members = ["crates/osu-core"]'))
    shutil.copyfile(ROOT / "Cargo.lock", work / "Cargo.lock")
    env = dict(os.environ, CARGO_TARGET_DIR=str(work / "target"), CARGO_NET_OFFLINE="true")
    env.pop("OSU_RS_ALLOW_SKIP", None)
    original = (work / file).read_text(encoding="utf-8")
    sources = {}
    programs = {}
    results = {}
    for i, path in enumerate(agents, 1):
        name = f"agent{i}"
        try:
            sources[name] = proposal(path, original)
        except (OSError, ValueError) as exc:
            results[name] = {"error": str(exc)}
            print(name, "rejected", exc, flush=True)

    def build(name, source):
        (work / file).write_text(source, encoding="utf-8")
        with (work / (name + ".log")).open("w") as log:
            subprocess.run(["cargo", "build", "--profile", "fasttest", "--example", "probe"],
                           cwd=work, env=env, stdout=log, stderr=log, check=True, timeout=600)
        suffix = ".exe" if os.name == "nt" else ""
        binary = work / (name + suffix)
        shutil.copy2(work / "target/fasttest/examples" / ("probe" + suffix), binary)
        programs[name] = binary
        if profile:
            return
        return probe(name, "check")

    def probe(name, mode):
        return subprocess.check_output([programs[name], mode, MAPS], cwd=work, text=True,
                                       timeout=60).strip()

    def compare(name, mode, pairs):
        samples = []
        for i in range(pairs):
            order = ["original", name]
            if i % 2:
                order.reverse()
            sample = {k: float(probe(k, mode)) for k in order}
            if not all(math.isfinite(t) and t > 0 for t in sample.values()):
                raise ValueError("invalid timing")
            samples.append(sample)
        speed = statistics.median(1 - s[name] / s["original"] for s in samples)
        results[name][mode] = {"pairs_ms": samples, "median_reduction": speed}
        print(name, mode, f"{speed:.1%}", flush=True)
        return speed

    if profile:
        build("profile", instrument(original))
        trial = subprocess.run([programs["profile"], "train", MAPS], cwd=work, text=True,
                               capture_output=True, check=True, timeout=60)
        report = json.dumps(profile_report(trial.stderr), indent=2)
        (work / "profile.json").write_text(report)
        print(report)
        return

    expected = build("original", original)
    print(expected, flush=True)
    # Confirm that incorrect geometry is rejected before selecting on time.
    if target == "sliders":
        broken = original.replace(MARK, "    if control_points.len() == 3 { return control_points.to_vec(); }\n" + MARK)
        negative = build("negative", broken)
    else:
        loader = work / SOURCE.with_name("beatmap.rs")
        clean = loader.read_text(encoding="utf-8")
        broken = clean.replace("let mut map = build(legacy, mods);",
                               "let mut map = build(legacy, mods); map.metadata.title.push('!');")
        try:
            loader.write_text(broken, encoding="utf-8")
            negative = build("negative", broken if file.name == "beatmap.rs" else original)
        finally:
            loader.write_text(clean, encoding="utf-8")
    if negative == expected:
        raise RuntimeError("incorrect control escaped the geometry check")

    scores = {}

    def evaluate(name):
        source = sources[name]
        record = results[name] = {"sha256": hashlib.sha256(source.encode()).hexdigest()}
        if agents:
            (work / (name + ".rs")).write_text(source, encoding="utf-8")
        try:
            record["signature"] = build(name, source)
            if record["signature"] != expected:
                record["error"] = "map output mismatch"
            else:
                scores[name] = compare(name, "train", 6)
        except (subprocess.SubprocessError, ValueError) as exc:
            record["error"] = str(exc)
        if "error" in record:
            print(name, "rejected", record["error"], flush=True)

    def specialize(sizes):
        name = "size" + "".join(map(str, sizes))
        sources[name] = variant(original, sizes)
        evaluate(name)
        return scores.get(name, float("-inf"))

    if agents:
        for name in sources:
            evaluate(name)
    else:
        singles = {s: specialize((s,)) for s in (2, 3, 4)}
        best = sorted(singles, key=singles.get, reverse=True)
        for sizes in [tuple(sorted(best[:2])), (2, 3, 4), (2, 3, 4, 5)]:
            specialize(sizes)
    name = max(scores, key=scores.get, default=None)
    accepted = False
    if not train_only and name and scores[name] > 0:
        try:
            gain = compare(name, "holdout", 12)
            pairs = results[name]["holdout"]["pairs_ms"]
            accepted = gain > 0 and sum(p[name] < p["original"] for p in pairs) >= 9
        except (subprocess.SubprocessError, ValueError) as exc:
            results[name]["error"] = str(exc)
    (work / "results.json").write_text(json.dumps(
        dict(target=target, source=file.as_posix(), original=expected,
             rejected_control=negative, winner=name if accepted else None,
             train_only=train_only, candidates=results), indent=2))
    if not accepted:
        (work / file).write_text(original, encoding="utf-8")
        if not scores:
            raise SystemExit("All candidates rejected. Inspect results.json and build logs.")
        print("Training only." if train_only else "No repeatable gain. Keeping the original.")
        return
    selected = sources[name]
    (work / file).write_text(selected, encoding="utf-8")
    patch = difflib.unified_diff(original.splitlines(True), selected.splitlines(True),
                                 f"a/{file.as_posix()}", f"b/{file.as_posix()}")
    (work / "candidate.patch").write_text("".join(patch), encoding="utf-8", newline="\n")
    print("Experimental candidate only. Run oracle and crate checks before adoption.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--agent", action="append", type=Path, default=[],
                        help="reviewed replacement source (repeat for each T3 proposal)")
    parser.add_argument("--profile", action="store_true", help="measure stages on long_hard")
    parser.add_argument("--target", choices=TARGETS, default="sliders")
    parser.add_argument("--train-only", action="store_true", help="feedback without holdout timing or patch")
    args = parser.parse_args()
    run(args.agent, args.train_only, args.target, args.profile)
