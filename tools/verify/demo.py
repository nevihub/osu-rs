"""Run a reproducible fault-injection demo against isolated copies of osu-core Vec2."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
SOURCE = HERE.parents[1] / "crates/osu-core/src/vec2.rs"
DISTANCE = "((b.x - a.x) * (b.x - a.x) + (b.y - a.y) * (b.y - a.y)).sqrt()"
HARNESS = r"""
mod vec2;
use vec2::Vec2;

#[cfg(stronger)]
#[test]
fn distance_includes_both_axes() {
    let a = Vec2::new(-2.0, 7.0);
    let b = Vec2::new(1.0, 3.0);
    assert_eq!(Vec2::distance(a, b), 5.0);
    assert_eq!(Vec2::distance(b, a), 5.0);
    assert_eq!(Vec2::distance(a, a), 0.0);
}

#[test]
#[ignore = "measured separately by the performance command"]
fn measure_distance() {
    use std::hint::black_box;
    use std::time::Instant;
    let mut samples = Vec::new();
    for _ in 0..10 {
        let start = Instant::now();
        for i in 0..1_000_000 {
            let p = Vec2::new((i % 512) as f32, (i % 384) as f32);
            black_box(Vec2::distance(black_box(p), Vec2::new(256.0, 192.0)));
        }
        samples.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    let samples = &mut samples[1..];
    samples.sort_by(f64::total_cmp);
    println!("median_ms={:.6}", samples[4]);
    println!("samples_ms={samples:?}");
}
"""


def attempt(folder, label, code, strong, limit, expected):
    work = folder / label
    work.mkdir()
    (work / "vec2.rs").write_text(code, encoding="utf-8")
    (work / "demo.rs").write_text(HARNESS, encoding="utf-8")
    binary = str(work / ("probe.exe" if os.name == "nt" else "probe"))
    build = ["rustc", "--edition=2021", "--test", "-O", "demo.rs", "-o", binary]
    if os.name == "nt" and "windows-msvc" in subprocess.check_output(["rustc", "-vV"], text=True):
        build.extend(["-C", "linker=rust-lld.exe"])
    if strong:
        build.extend(["--cfg", "stronger"])
    commands = [
        {"id": "compile", "argv": build},
        {"id": "behavior", "kind": "test", "parser": "cargo-test", "argv": [binary]},
        {"id": "speed", "kind": "performance",
         "argv": [binary, "--ignored", "--exact", "measure_distance", "--nocapture"],
         "metrics": [{"name": "million_ms", "pattern": r"median_ms=([0-9.]+)", "budget_max": limit}]},
    ]
    profile = {"source": ["vec2.rs", "demo.rs", "checks.json"], "commands": commands}
    (work / "checks.json").write_text(json.dumps(profile, indent=2), encoding="utf-8")
    start = time.perf_counter()
    run = subprocess.run([sys.executable, "-I", str(HERE / "verify.py"), "feedback", "checks.json"],
                         cwd=work, capture_output=True)
    seconds = time.perf_counter() - start
    (work / "diagnostics.txt").write_bytes(run.stderr)
    reports = list(work.glob(".verify-state/feedback-*/report.json"))
    if len(reports) != 1:
        raise RuntimeError(f"{label}: missing report, see {work / 'diagnostics.txt'}")
    report = json.loads(reports[0].read_text(encoding="utf-8"))
    failed = [c["id"] for c in report["commands"] if c["status"] != "passed"]
    if (run.returncode != int(bool(expected)) or report["ok"] != (not expected)
            or failed != expected or len(report["commands"]) != 3 or not report["performance"]):
        raise RuntimeError(f"{label}: unexpected outcome, see {work / 'diagnostics.txt'}")
    tests = report["tests"]
    if tests["failed"] != int("behavior" in expected) or tests["passed"] + tests["failed"] != 2 + strong:
        raise RuntimeError(f"{label}: unexpected test counts {tests}")
    ms = report["performance"][0]["value"]
    print(f"{label:16} {tests['passed']} passed  {tests['failed']} failed  {ms:7.3f} ms/M  "
          f"{seconds:.2f}s total  {failed or 'pass'}", flush=True)
    return {"case": label, "tests": tests, "failed": failed, "ms": ms, "seconds": seconds,
            "report": str(reports[0].relative_to(folder))}


def main():
    code = SOURCE.read_text(encoding="utf-8")
    if code.count(DISTANCE) != 1:
        raise SystemExit("Vec2 changed. Review the demo mutation before rerunning.")
    state = HERE.parents[1] / ".verify-state"
    state.mkdir(exist_ok=True)
    folder = Path(tempfile.mkdtemp(prefix="vec2-", dir=state))
    print(folder, flush=True)
    wrong = code.replace(DISTANCE, "(b.x - a.x).abs()")
    slow = code.replace(DISTANCE, "for _ in 0..64 { std::hint::black_box(" +
                        DISTANCE.replace("b.x", "std::hint::black_box(b.x)") + "); }\n        " + DISTANCE)
    results = [attempt(folder, "baseline", code, True, None, [])]
    limit = 3 * results[0]["ms"]
    for label, variant, strong, failed in [
        ("blind-spot", wrong, False, []),
        ("wrong-distance", wrong, True, ["behavior"]),
        ("extra-work", slow, True, ["speed"]),
        ("restored", code, True, []),
    ]:
        results.append(attempt(folder, label, variant, strong, limit, failed))
    (folder / "summary.json").write_text(json.dumps({"limit_ms": limit, "runs": results}, indent=2),
                                         encoding="utf-8")


if __name__ == "__main__":
    main()
