"""Bloat budgets: how big the code and the program are, against tools/check/bloat-budgets.json.

Measures (each exits 1 when over its budget):
  exe_mb               the release exe (repo-root osu-rs.exe, the desktop copy)
  deps_total           packages in the dependency graph (cargo metadata)
  deps_duplicated      crates linked in more than one version (cargo tree -d)
  unused_deps          dependencies no code uses (cargo machete; skipped with a note when it is not installed)
  big_files            source files over 2,500 lines
  own_lines.<crate>    lines of each crate's src files that carry no `// lazer:` marker (our own code; ported code grows with
                       lazer and is not budgeted) and no `// stable:` marker
  stable_lines.<crate> lines of each crate's src files that carry a `// stable:` marker and no `// lazer:` one: the stable
                       look, matched to the owner's captures because stable has no source to port; budgeted apart so
                       the stable look's growth does not eat the budget of our own lazer-side code
  shortcuts            `shortcut:` notes

Usage:
    bash tools/check/bloat-budget.sh               # verdict
    bash tools/check/bloat-budget.sh --calibrate   # print the numbers only, to set a budget
    bash tools/check/bloat-budget.sh --base <ref>  # a file over 2,500 lines that grew since <ref> fails (default HEAD)
Raise a budget only with a reason in the commit message.
"""
import argparse
import json
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BIG = 2500


def run(cmd):
    return subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True, encoding="utf-8", errors="replace")


def measure():
    out = {}
    exe = ROOT / "osu-rs.exe"
    if exe.exists():
        out["exe_mb"] = round(exe.stat().st_size / 1048576, 2)

    meta = json.loads(run(["cargo", "metadata", "--format-version", "1", "--locked"]).stdout)
    out["deps_total"] = len(meta["packages"])
    tree = run(["cargo", "tree", "-d", "--depth", "0", "-e", "normal", "--locked"])
    if tree.returncode != 0:
        sys.exit(f"cargo tree failed: {tree.stderr.strip()[:300]}")
    dup = tree.stdout
    out["deps_duplicated"] = len({l.split()[0] for l in dup.splitlines() if re.match(r"^[a-z0-9_-]+ v", l)})

    if shutil.which("cargo-machete"):
        r = run(["cargo", "machete"])
        # lines like `\tdep_name` under a `crate -- path:` header
        out["unused_deps"] = sum(1 for l in r.stdout.splitlines() if l.startswith("\t") and l.strip())
    else:
        print("note: cargo-machete is not installed; unused_deps skipped", file=sys.stderr)

    big = []
    for f in sorted((ROOT / "crates").glob("*/src/**/*.rs")):
        text = f.read_text(encoding="utf-8", errors="replace")
        n = text.count("\n")
        crate = f.relative_to(ROOT / "crates").parts[0]
        if n > BIG:
            big.append((f.relative_to(ROOT).as_posix(), n))
        if "// lazer:" not in text:
            key = f"{'stable_lines' if '// stable:' in text else 'own_lines'}.{crate}"
            out[key] = out.get(key, 0) + n
    out["big_files"] = len(big)
    out["shortcuts"] = sum(
        1
        for f in (ROOT / "crates").rglob("*.rs")
        if "target" not in f.parts
        for l in f.read_text(encoding="utf-8", errors="replace").splitlines()
        if re.search(r"//[/!]?\s*shortcut:", l)
    )
    return out, big


def grew_files(base, big):
    """Files already over BIG lines that are bigger than at `base` ref: (path, before, after).

    A file that did not exist at `base` counts as 0 lines there, so a new big file grew too.
    """
    if run(["git", "rev-parse", "--verify", f"{base}^{{commit}}"]).returncode != 0:
        sys.exit(f"error: --base {base!r} is not a commit in this repository")
    grew = []
    for path, after in big:
        r = run(["git", "show", f"{base}:{path}"])
        before = r.stdout.count("\n") if r.returncode == 0 else 0
        if after > before:
            grew.append((path, before, after))
    return grew


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--calibrate", action="store_true")
    ap.add_argument("--base", default="HEAD", help="git ref big files are compared with: a file over 2,500 lines that grew since it fails (default HEAD)")
    ap.add_argument("--budgets", default=str(Path(__file__).with_name("bloat-budgets.json")))
    a = ap.parse_args()
    vals, big = measure()
    if a.calibrate:
        print(json.dumps(vals, indent=2, sort_keys=True))
        for path, n in big:
            print(f"big file: {path} ({n})")
        for path, before, after in grew_files(a.base, big):
            print(f"grew: {path} {before} -> {after}")
        return 0
    budgets = json.loads(Path(a.budgets).read_text(encoding="utf-8"))["budgets"]
    bad = 0
    print(f"{'measure':28} {'now':>10} {'budget':>10}  verdict")
    for k in sorted(set(budgets) | set(vals)):
        v, b = vals.get(k), budgets.get(k)
        if v is None:
            verdict = "did not run"
            bad += k != "unused_deps"
        elif b is None:
            verdict = "NO BUDGET"
            bad += 1
        elif v > b:
            verdict = "OVER BUDGET"
            bad += 1
        else:
            verdict = "ok"
        print(f"{k:28} {'' if v is None else v:>10} {'' if b is None else b:>10}  {verdict}")
    for path, n in big:
        print(f"big file: {path} ({n})")
    grew = grew_files(a.base, big)
    for path, before, after in grew:
        print(f"grew: {path} {before} -> {after}")
    if grew:
        bad += 1
    if bad:
        print(f"{bad} measure(s) over budget or without one")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
