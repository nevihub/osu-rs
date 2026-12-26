"""Runs every test that needs no private reference data, on a clean checkout (GitHub: .github/workflows/checks.yml).

reference/maps, reference/golden and .assets hold game content and are never in git. The tests that read them are named in
needs-reference-data.txt; `tools/orch/check-merge.sh` runs those of the changed crates on a machine that has the data. Every other test must pass here.
No test is skipped with OSU_RS_ALLOW_SKIP, and a test missing from the list fails instead of passing unseen.

    python -I tools/ci/run_tests.py [nextest arguments]
"""
import collections
import json
import os
import pathlib
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[2]
LIST = pathlib.Path(__file__).with_name("needs-reference-data.txt")


def read_list(text):
    """{nextest binary id: {test names}}"""
    tests = collections.defaultdict(set)
    for line in text.splitlines():
        line = line.split("#")[0].strip()
        if line:
            binary, name = line.split()
            tests[binary].add(name)
    return tests


def filterset(tests):
    groups = (f"(binary_id(={b}) & ({' | '.join(f'test(={n})' for n in sorted(names))}))" for b, names in sorted(tests.items()))
    return f"not ({' | '.join(groups)})"


def main(extra):
    tests = read_list(LIST.read_text(encoding="utf-8"))
    env = {k: v for k, v in os.environ.items() if k != "OSU_RS_ALLOW_SKIP"}
    with tempfile.TemporaryDirectory() as tmp:
        settings = pathlib.Path(tmp, "settings.json")
        settings.write_text("{}", encoding="utf-8")
        env["OSU_RS_SETTINGS"] = str(settings)
        config = pathlib.Path(tmp, "nextest.toml")  # the filter is too long for a Windows command line
        text = (ROOT / ".config/nextest.toml").read_text(encoding="utf-8")
        for old, new in [
            ("[profile.default]\n", f"[profile.default]\ndefault-filter = {json.dumps(filterset(tests))}\n"),
            ("terminate-after = 5 ", "terminate-after = 15 "),  # the runners draw in software
        ]:
            if text.count(old) != 1:
                sys.exit(f"error: .config/nextest.toml has no single {old!r}")
            text = text.replace(old, new)
        config.write_text(text, encoding="utf-8")
        command = ["cargo", "nextest", "run", "--config-file", str(config), "--cargo-profile", "fasttest", "--workspace", *extra]
        code = subprocess.run(command, cwd=ROOT, env=env).returncode
    note = f"{sum(map(len, tests.values()))} tests are listed as needing private lazer data or a quiet machine and are left out here. The merge check runs those of the crates a change touches."
    print(note)
    if summary := os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(summary, "a", encoding="utf-8") as f:
            f.write(note + "\n")
    return code


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
