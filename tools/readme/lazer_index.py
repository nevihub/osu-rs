"""Writes docs/LAZER-INDEX.md: for each lazer or osu-framework source file, the Rust code ported from it.

It reads every `// lazer: <Class.Method ...>` mark in crates/, finds the class's .cs file in reference/upstream,
and groups the marks by lazer folder. Run after a port lands:
    python -I tools/readme/lazer_index.py
"""
import collections
import os
import re
import subprocess

ROOT = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
UPSTREAM = os.path.join(ROOT, "reference", "upstream")
OUT = os.path.join(ROOT, "docs", "LAZER-INDEX.md")
MARK = re.compile(r"//[/!]? lazer: (.*)")
CLASS = re.compile(r"\b([A-Z][A-Za-z0-9]+)(?:\.([A-Za-z_][A-Za-z0-9_]*))?")


def cs_files():
    """Class name -> upstream .cs path (relative to reference/upstream), skipping tests and other rulesets."""
    found = {}
    skip = ("Tests", "Rulesets.Taiko", "Rulesets.Catch", "Rulesets.Mania", "Templates", "Benchmarks", "iOS", "Android")
    for dirpath, dirs, files in os.walk(UPSTREAM):
        rel = os.path.relpath(dirpath, UPSTREAM).replace("\\", "/")
        if any(s in rel for s in skip):
            continue
        for f in files:
            if f.endswith(".cs"):
                found.setdefault(f[:-3], f"{rel}/{f}")
    return found


def marks():
    out = subprocess.check_output(["git", "grep", "-n", "-E", r"//[/!]? lazer: ", "--", "crates"], cwd=ROOT,
                                  text=True, encoding="utf-8")
    for line in out.splitlines():
        parts = line.split(":", 2)
        if len(parts) != 3 or not parts[1].isdigit():
            continue
        path, num, text = parts
        m = MARK.search(text)
        if m:
            yield path, int(num), m.group(1).strip()


def main():
    classes = cs_files()
    by_file = collections.defaultdict(lambda: collections.defaultdict(list))  # cs -> rust file -> [(line, member)]
    unmatched = 0
    total = 0
    for path, num, text in marks():
        total += 1
        hit = None
        for m in CLASS.finditer(text.replace("`", "")):
            if m.group(1) in classes:
                hit = m
                break
        if not hit:
            unmatched += 1
            continue
        by_file[classes[hit.group(1)]][path].append((num, hit.group(2) or ""))

    folders = collections.defaultdict(list)
    for cs in by_file:
        folders[cs.rsplit("/", 1)[0]].append(cs)

    lines = ["# Lazer index", "",
             "Where each lazer and osu-framework file was ported to. Made by `tools/readme/lazer_index.py` from the "
             "`// lazer:` marks in the code; don't edit by hand.", "",
             f"{total} marks, {total - unmatched} matched to {len(by_file)} upstream files. "
             f"The other {unmatched} describe behaviour without naming a class.", ""]
    for folder in sorted(folders):
        lines += [f"## {folder}", "", "| Lazer file | Ported to |", "|---|---|"]
        for cs in sorted(folders[folder]):
            cells = []
            for rust, hits in sorted(by_file[cs].items()):
                hits.sort()
                members = sorted({m for _, m in hits if m})
                first = hits[0][0]
                name = rust.removeprefix("crates/")
                label = f"[{name}](../{rust}#L{first})"
                if members:
                    shown = ", ".join(f"`{m}`" for m in members[:6]) + (", ..." if len(members) > 6 else "")
                    label += f" ({shown})"
                cells.append(label)
            lines.append(f"| `{cs.rsplit('/', 1)[1]}` | {'<br>'.join(cells)} |")
        lines.append("")
    with open(OUT, "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines))
    print(f"{total} marks, {total - unmatched} matched, {len(by_file)} upstream files, {len(folders)} folders -> {OUT}")


if __name__ == "__main__":
    main()
