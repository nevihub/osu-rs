"""Lists the `shortcut:` notes in the code (guesses and unported parts, see AGENTS.md), counted per crate.

Usage:  python tools/shortcuts.py            counts per crate and file
        python tools/shortcuts.py <crate>    every note in that crate, one line each
"""
import pathlib, re, sys, collections

root = pathlib.Path(__file__).resolve().parent.parent
pat = re.compile(r"(?://|//!|///)\s*shortcut:\s*(.*)")
notes = []
for f in sorted((root / "crates").rglob("*.rs")):
    if "target" in f.parts:
        continue
    for n, line in enumerate(f.read_text(encoding="utf-8", errors="replace").splitlines(), 1):
        m = pat.search(line)
        if m:
            rel = f.relative_to(root).as_posix()
            notes.append((rel.split("/")[1], rel, n, m.group(1).strip()))

if len(sys.argv) > 1:
    for crate, rel, n, text in notes:
        if crate == sys.argv[1]:
            print(f"{rel}:{n}  {text[:150]}")
    sys.exit(0)
by_crate = collections.Counter(c for c, *_ in notes)
by_file = collections.Counter((c, r) for c, r, *_ in notes)
print(f"{len(notes)} shortcut notes")
for crate, k in by_crate.most_common():
    top = ", ".join([f"{r.split('/', 2)[2]} ({k2})" for (c, r), k2 in by_file.most_common() if c == crate][:3])
    print(f"  {crate:14} {k:4}   most in: {top}")
