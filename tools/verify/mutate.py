"""Run cargo-mutants against a disposable, dependency-free Rust module."""
import argparse
from collections import Counter
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile


def assess(inventory, report, logs, status):
    """Only count a caught mutant when the Rust test harness reports a failure."""
    names = Counter(item["name"] for item in inventory)
    if not names or any(count != 1 for count in names.values()):
        raise ValueError("empty or ambiguous mutation inventory")
    rows = report["outcomes"]
    if not report.get("end_time") or not rows or rows[0]["scenario"] != "Baseline":
        raise ValueError("missing baseline or unfinished run")
    if rows[0]["summary"] != "Success" or not re.search(
            r"(?m)^test result: ok\. [1-9]\d* passed;", logs(rows[0])):
        raise ValueError("baseline did not pass any tests")
    mutants = rows[1:]
    if Counter(row["scenario"]["Mutant"]["name"] for row in mutants) != names:
        raise ValueError("mutation outcomes differ from inventory")
    missed = []
    for row in mutants:
        name = row["scenario"]["Mutant"]["name"]
        if row["summary"] == "MissedMutant":
            missed.append(name)
        elif row["summary"] != "CaughtMutant" or not re.search(
                r"(?m)^test result: FAILED\. \d+ passed; [1-9]\d* failed;", logs(row)):
            raise ValueError(f"no confirmed test failure for {name}: {row['summary']}")
    if (report["total_mutants"], report["caught"], report["missed"], status) != (
            len(names), len(names) - len(missed), len(missed), 2 if missed else 0):
        raise ValueError("inconsistent mutant totals or exit code")
    return {"caught": len(names) - len(missed), "missed": len(missed), "survivors": missed}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("module", type=Path)
    parser.add_argument("--filter", required=True, help="cargo-mutants name regex")
    parser.add_argument("--tests", type=Path, help="additional Rust tests appended to the scratch copy")
    args = parser.parse_args()
    state = Path(".verify-state").resolve()
    state.mkdir(exist_ok=True)
    work = Path(tempfile.mkdtemp(prefix="mutants-", dir=state))
    print(f"Mutation evidence: {work}", flush=True)
    source = args.module.read_bytes()
    if args.tests:
        source += b"\n" + args.tests.read_bytes()
    (work / "lib.rs").write_bytes(source)
    (work / "Cargo.toml").write_text(
        '[package]\nname="probe"\nversion="0.0.0"\nedition="2024"\n[workspace]\n'
        '[lib]\npath="lib.rs"\ndoctest=false\n', encoding="utf-8")
    env = {k: v for k, v in os.environ.items() if not k.startswith("CARGO_MUTANTS_")}
    env.update(CARGO_TARGET_DIR=str(work / "target"), CARGO_NET_OFFLINE="true",
               CARGO_BUILD_JOBS="2", CARGO_TERM_COLOR="never")
    # --in-place is restricted to the new scratch crate above.
    cmd = ["cargo", "mutants", "--no-config", "--in-place", "--no-shuffle",
           "--timeout", "15", "--build-timeout", "90", "--re", args.filter]
    run = subprocess.run(cmd, cwd=work, env=env)
    out = work / "mutants.out"

    def logs(row):
        return (out / row["log_path"]).read_text(encoding="utf-8", errors="replace")

    inventory = json.loads((out / "mutants.json").read_bytes())
    if not inventory:
        raise ValueError("no mutations selected, check the filter")
    summary = assess(inventory, json.loads((out / "outcomes.json").read_bytes()), logs, run.returncode)
    (work / "summary.json").write_text(json.dumps(summary, indent=2), encoding="utf-8")
    for name in summary["survivors"]:
        print(f"Survived: {name}")
    print(f"caught={summary['caught']}\nmissed={summary['missed']}")
    print(f"Mutation evidence: {work}")
    return int(bool(summary["missed"]))


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, KeyError, TypeError) as exc:
        print(f"Mutation run incomplete: {exc}", file=sys.stderr)
        sys.exit(2)
