"""Search for faster slider construction in a disposable osu-core build."""
import difflib
import json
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


def run():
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
    original = (work / SOURCE).read_text()
    programs = {}
    results = {}

    def build(name, source):
        (work / SOURCE).write_text(source)
        with (work / (name + ".log")).open("w") as log:
            subprocess.run(["cargo", "build", "--profile", "fasttest", "--example", "probe"],
                           cwd=work, env=env, stdout=log, stderr=log, check=True)
        suffix = ".exe" if os.name == "nt" else ""
        binary = work / (name + suffix)
        shutil.copy2(work / "target/fasttest/examples" / ("probe" + suffix), binary)
        programs[name] = binary
        return probe(name, "check")

    def probe(name, mode):
        return subprocess.check_output([programs[name], mode, MAPS], cwd=work, text=True).strip()

    def compare(name, mode, pairs):
        samples = []
        for i in range(pairs):
            order = ["original", name]
            if i % 2:
                order.reverse()
            samples.append({k: float(probe(k, mode)) for k in order})
        speed = statistics.median(1 - s[name] / s["original"] for s in samples)
        results[name][mode] = {"pairs_ms": samples, "median_reduction": speed}
        print(name, mode, f"{speed:.1%}", flush=True)
        return speed

    expected = build("original", original)
    print(expected, flush=True)
    # Confirm that incorrect geometry is rejected before selecting on time.
    broken = original.replace(MARK, "    if control_points.len() == 3 { return control_points.to_vec(); }\n" + MARK)
    negative = build("negative", broken)
    if negative == expected:
        raise RuntimeError("incorrect control escaped the geometry check")

    def evaluate(sizes):
        name = "size" + "".join(map(str, sizes))
        signature = build(name, variant(original, sizes))
        results[name] = {"signature": signature}
        if signature != expected:
            print(name, "rejected", flush=True)
            return -1
        return compare(name, "train", 6)

    # First try individual specializations, then combine the two best.
    scores = {s: evaluate(s) for s in [(2,), (3,), (4,)]}
    best = sorted(scores, key=scores.get, reverse=True)
    for sizes in [tuple(sorted(best[0] + best[1])), (2, 3, 4), (2, 3, 4, 5)]:
        scores[sizes] = evaluate(sizes)
    winner = max(scores, key=scores.get)
    name = "size" + "".join(map(str, winner))
    accepted = False
    if scores[winner] > 0:
        gain = compare(name, "holdout", 12)
        pairs = results[name]["holdout"]["pairs_ms"]
        accepted = gain > 0 and sum(p[name] < p["original"] for p in pairs) >= 9
    (work / "results.json").write_text(json.dumps(
        dict(original=expected, rejected_control=negative, winner=name if accepted else None,
             candidates=results), indent=2))
    if not accepted:
        (work / SOURCE).write_text(original)
        print("No repeatable gain. Keeping the original.")
        return
    selected = variant(original, winner)
    (work / SOURCE).write_text(selected)
    patch = difflib.unified_diff(original.splitlines(True), selected.splitlines(True),
                                 f"a/{SOURCE.as_posix()}", f"b/{SOURCE.as_posix()}")
    (work / "candidate.patch").write_text("".join(patch))
    print("Experimental candidate only. Run oracle and crate checks before adoption.")


if __name__ == "__main__":
    run()
