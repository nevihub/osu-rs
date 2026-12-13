"""Bloat budgets: how big the code and the program are, against tools/check/bloat-budgets.json.

Measures (each exits 1 when over its budget):
  exe_mb               the Windows release exe (repo-root osu-rs.exe, the desktop copy), when that file is present;
                       on a non-Windows host with no osu-rs.exe it is reported as not run (Windows artifact),
                       never as if it had run, and exe_mb_native takes its place there
  exe_mb_native        this host's repo-root binary (osu-rs.exe on Windows, osu-rs elsewhere), only when it differs
                       from exe_mb: budgeted only when a budget key is set for it, otherwise informational
  deps_total           packages in the dependency graph (cargo metadata)
  deps_duplicated      crates linked in more than one version for the Windows release target
                       (cargo tree -d --target x86_64-pc-windows-msvc), on every host, so the existing Windows
                       budget keeps meaning the same thing on a Mac
  deps_duplicated_native  the same count for this host's target (cargo tree -d, no --target), only when the host
                       is not the Windows target: budgeted only when a budget key is set for it, otherwise informational
  unused_deps          dependencies no code uses (cargo machete; skipped with a note when it is not installed)
  big_files            source files over 2,500 lines
  own_lines.<crate>    our own lines per crate, counted per block (see classify_counts): lines from a `// lazer:` marker
                       to the end of the item it marks are ported and not budgeted; every other line is own
  stable_lines.<crate> lines of each crate's src files that carry a `// stable:` marker and no `// lazer:` one: the stable
                       look, matched to the owner's captures because stable has no source to port; budgeted apart so
                       the stable look's growth does not eat the budget of our own lazer-side code
  hidden_lazer_doc_lines.<crate>  informational only, never budgeted: lines of each crate's files whose module doc
                       starts with `//! lazer:` (counted wholly as ported by classify_counts) that no explicit
                       `// lazer:` marker's item covers -- how much our own code the whole-file rule hides
  shortcuts            `shortcut:` notes

Usage:
    bash tools/check/bloat-budget.sh               # verdict
    bash tools/check/bloat-budget.sh --calibrate   # print the numbers only, to set a budget
    bash tools/check/bloat-budget.sh --base <ref>  # a file over 2,500 lines that grew since <ref> fails (default HEAD)
Raise a budget only with a reason in the commit message.
"""
import argparse
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BIG = 2500
WINDOWS_TARGET = "x86_64-pc-windows-msvc"
# Budget keys that are enforced only when tools/check/bloat-budgets.json sets a budget for them: they describe
# this host, so a Windows run (which never emits them) must not fail because a Mac budget exists in the file.
NATIVE_KEYS = ("deps_duplicated_native", "exe_mb_native")


def run(cmd):
    return subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True, encoding="utf-8", errors="replace")


LAZER_MARK = re.compile(r"//[/!]*\s*lazer:")


def _cleaned_lines(text):
    """`text` with comments and string/char contents removed (newlines kept): braces in them must not count."""
    out = []
    i, n = 0, len(text)
    state, block_depth, raw_hashes = None, 0, 0
    while i < n:
        c = text[i]
        if state == "line_comment":
            if c == "\n":
                state = None
                out.append(c)
            i += 1
        elif state == "block_comment":
            if text.startswith("/*", i):
                block_depth += 1
                i += 2
            elif text.startswith("*/", i):
                block_depth -= 1
                i += 2
                if block_depth == 0:
                    state = None
            else:
                if c == "\n":
                    out.append(c)
                i += 1
        elif state == "string":
            if c == "\\":
                i += 2
            elif c == '"':
                state = None
                i += 1
            else:
                if c == "\n":
                    out.append(c)
                i += 1
        elif state == "raw_string":
            needle = '"' + "#" * raw_hashes
            if text.startswith(needle, i):
                state = None
                i += len(needle)
            else:
                if c == "\n":
                    out.append(c)
                i += 1
        elif state == "char":
            if c == "\\":
                i += 2
            elif c == "'":
                state = None
                i += 1
            else:
                if c == "\n":
                    out.append(c)
                    state = None
                i += 1
        elif c == "\n":
            out.append(c)
            i += 1
        elif text.startswith("//", i):
            state = "line_comment"
            i += 2
        elif text.startswith("/*", i):
            state, block_depth = "block_comment", 1
            i += 2
        elif c == '"':
            state = "string"
            i += 1
        elif c == "r" and (i == 0 or not (text[i - 1].isalnum() or text[i - 1] == "_")):
            j, hashes = i + 1, 0
            while j < n and text[j] == "#":
                hashes += 1
                j += 1
            if j < n and text[j] == '"':
                state, raw_hashes, i = "raw_string", hashes, j + 1
            else:
                out.append(c)
                i += 1
        elif c == "'":
            nxt = text[i + 1] if i + 1 < n else ""
            if nxt == "\\" or (nxt and i + 2 < n and text[i + 2] == "'"):
                state = "char"
                i += 1
            else:  # a lifetime such as `'a`: ordinary code characters
                out.append(c)
                i += 1
        else:
            out.append(c)
            i += 1
    return "".join(out).splitlines()


def _is_comment(line):
    return line.lstrip().startswith("//")


def _next_code(lines, j):
    while j < len(lines):
        s = lines[j].lstrip()
        if lines[j].strip() == "" or _is_comment(lines[j]) or s.startswith("#[") or s.startswith("#!["):
            j += 1
        else:
            break
    return j


def _item_end(clean, start):
    """Last line of the item starting at `start`: its closing brace, or the line ending it with `;`."""
    depth = paren = 0
    seen_brace = False
    for i in range(start, len(clean)):
        c = clean[i]
        opens, closes = c.count("{"), c.count("}")
        depth += opens - closes
        paren += c.count("(") - c.count(")") + c.count("[") - c.count("]")
        seen_brace = seen_brace or opens > 0
        if seen_brace and depth == 0:
            return i
        if depth < 0:
            return i - 1
        if not seen_brace and ";" in c and paren <= 0:
            return i
    return len(clean) - 1


def _is_whole_file_lazer_doc(lines):
    """True when the module doc at the very top (`//!` lines, and blank lines, before the first code line)
    carries a `// lazer:` marker: classify_counts then counts the whole file as ported."""
    for line in lines:
        s = line.strip()
        if s == "" or s.startswith("//!") or s.startswith("#!["):
            if s.startswith("//!") and LAZER_MARK.search(line):
                return True
            continue
        break
    return False


def _ported_mask(text, lines):
    """One boolean per line: covered by an explicit `// lazer:` marker's item (see classify_counts).

    The whole-file module-doc rule is not applied here: a top `//! lazer:` marker covers the first item
    below it, as a comment marker in a body would, and every other covered line needs its own marker.
    """
    total = len(lines)
    clean = _cleaned_lines(text)
    clean += [""] * (total - len(clean))
    ported = [False] * total
    for idx, line in enumerate(lines):
        if not LAZER_MARK.search(line):
            continue
        if not _is_comment(line):  # trailing marker on a code line: this statement is the marked piece
            start, end = idx, _item_end(clean, idx)
        elif line.lstrip().startswith("///"):  # doc marker: the item below it, doc lines included
            start = idx
            while start > 0 and lines[start - 1].lstrip().startswith("///"):
                start -= 1
            j = _next_code(lines, idx + 1)
            end = _item_end(clean, j) if j < total else idx
        else:  # comment marker in a body: the next statement or block, an `else` chain included
            start = idx
            while start > 0 and _is_comment(lines[start - 1]):
                start -= 1
            j = _next_code(lines, idx + 1)
            end = _item_end(clean, j) if j < total else idx
            while True:
                k = _next_code(lines, end + 1)
                if k < total and clean[k].lstrip().startswith("else"):
                    end = _item_end(clean, k)
                else:
                    break
        for k in range(max(0, start), min(total, max(end, start) + 1)):
            ported[k] = True
    return ported


def classify_counts(text):
    """(own, stable) line counts for one source file; the rest of its lines are ported.

    Ported lines run from a `// lazer:` marker (also `///`/`//!` forms) to the end of the item it marks:
    a doc marker above a function/impl/struct/const marks that item (brace-matched on cleaned code, so
    braces in strings and comments do not count); a comment marker inside a body marks the next statement
    or block; a marker in the `//!` module doc at the very top (before the first code line) marks the
    whole file. A file that only draws the stable look keeps today's rule: a `// stable:` marker and no
    `// lazer:` marker anywhere counts every line as stable.
    """
    lines = text.splitlines()
    total = len(lines)
    if "// stable:" in text and "// lazer:" not in text:
        return 0, total
    if _is_whole_file_lazer_doc(lines):
        return 0, 0
    return total - sum(_ported_mask(text, lines)), 0


def hidden_lazer_doc_lines(text):
    """Lines a whole-file `//! lazer:` module doc hides from own_lines: in a file classify_counts counts
    wholly as ported only because its top module doc carries the marker, the lines no explicit marker's
    item covers (the same lines every other file would count as own, blank lines included). 0 for every
    other file, stable files included. Informational only; never budgeted."""
    lines = text.splitlines()
    if "// stable:" in text and "// lazer:" not in text:
        return 0
    if not _is_whole_file_lazer_doc(lines):
        return 0
    return len(lines) - sum(_ported_mask(text, lines))


def parse_host_triple(rustc_vv):
    """The `host:` line of `rustc -vV` output, or "" when it is not there."""
    for line in rustc_vv.splitlines():
        if line.startswith("host:"):
            return line.split(":", 1)[1].strip()
    return ""


def host_triple(run_fn=None):
    """This host's Rust target triple (from rustc -vV); "" when rustc does not answer."""
    r = (run_fn or run)(["rustc", "-vV"])
    return parse_host_triple(r.stdout or "") if r.returncode == 0 else ""


def count_duplicated(tree_stdout):
    """Duplicated crates in `cargo tree -d --depth 0` output: one per `name vX` line."""
    return len({l.split()[0] for l in tree_stdout.splitlines() if re.match(r"^[a-z0-9_-]+ v", l)})


def measure_exe(root=None, exe_suffix=None):
    """exe_mb (the Windows desktop exe, when present) and exe_mb_native (this host's binary, when different).

    On Windows both names are osu-rs.exe, so only exe_mb is emitted, exactly as before. On another host a
    present osu-rs.exe still counts as exe_mb, and a present osu-rs counts as exe_mb_native instead of
    silently standing in for the Windows artifact.
    """
    root = ROOT if root is None else Path(root)
    if exe_suffix is None:
        exe_suffix = ".exe" if os.name == "nt" else ""
    out = {}
    win_exe = root / "osu-rs.exe"
    if win_exe.exists():
        out["exe_mb"] = round(win_exe.stat().st_size / 1048576, 2)
    native_exe = root / f"osu-rs{exe_suffix}"
    if native_exe != win_exe and native_exe.exists():
        out["exe_mb_native"] = round(native_exe.stat().st_size / 1048576, 2)
    return out


def measure_deps(run_fn=None):
    """deps_total, deps_duplicated (the Windows release target, on every host) and, when this host is not
    that target, deps_duplicated_native (this host's own target). A tree that does not run leaves its key
    out, so the verdict loop reports it as not run (and fails) instead of aborting the other measures."""
    run_fn = run_fn or run
    out = {}
    meta_r = run_fn(["cargo", "metadata", "--format-version", "1", "--locked"])
    try:
        out["deps_total"] = len(json.loads(meta_r.stdout)["packages"])
    except (ValueError, KeyError, TypeError):
        print("note: cargo metadata did not run; deps_total and deps_duplicated skipped", file=sys.stderr)
        return out
    tree = run_fn(["cargo", "tree", "-d", "--depth", "0", "-e", "normal", "--locked", "--target", WINDOWS_TARGET])
    if tree.returncode != 0:
        print(f"note: cargo tree --target {WINDOWS_TARGET} did not run; deps_duplicated skipped: {tree.stderr.strip()[:300]}", file=sys.stderr)
    else:
        out["deps_duplicated"] = count_duplicated(tree.stdout)
    if host_triple(run_fn) != WINDOWS_TARGET:
        native = run_fn(["cargo", "tree", "-d", "--depth", "0", "-e", "normal", "--locked"])
        if native.returncode != 0:
            print(f"note: cargo tree (native target) did not run; deps_duplicated_native skipped: {native.stderr.strip()[:300]}", file=sys.stderr)
        else:
            out["deps_duplicated_native"] = count_duplicated(native.stdout)
    return out


def measure_verdict(key, value, budget, *, is_windows, is_windows_target_host):
    """(verdict text, counts as a failure) for one measure: the rules main() has always applied, plus the
    host distinctions -- a Windows-only measure that cannot run here is unsupported, not a failure and not
    a pass, and a native measure is informational until a budget key is set for it."""
    if key == "exe_mb" and value is None and not is_windows:
        return "did not run (Windows exe, unsupported on this host)", False
    if key in NATIVE_KEYS:
        applicable = not is_windows_target_host if key == "deps_duplicated_native" else not is_windows
        if not applicable:
            return "not applicable on this host", False
        if value is None:
            return "did not run", budget is not None
        if budget is None:
            return "no budget set (informational)", False
    elif value is None:
        return "did not run", key != "unused_deps"
    elif budget is None:
        return "NO BUDGET", True
    if value is not None and budget is not None and value > budget:
        return "OVER BUDGET", True
    return "ok", False


def measure():
    out = {}
    out.update(measure_exe())
    out.update(measure_deps())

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
        own, stable = classify_counts(text)
        out[f"own_lines.{crate}"] = out.get(f"own_lines.{crate}", 0) + own
        if stable:
            out[f"stable_lines.{crate}"] = out.get(f"stable_lines.{crate}", 0) + stable
        out[f"hidden_lazer_doc_lines.{crate}"] = out.get(f"hidden_lazer_doc_lines.{crate}", 0) + hidden_lazer_doc_lines(text)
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
    is_windows_target_host = host_triple() == WINDOWS_TARGET
    bad = 0
    print(f"{'measure':28} {'now':>10} {'budget':>10}  verdict")
    for k in sorted(set(budgets) | set(vals)):
        if k.startswith("hidden_lazer_doc_lines."):
            continue  # informational only (see hidden_lazer_doc_lines): printed below, never budgeted
        v, b = vals.get(k), budgets.get(k)
        verdict, failed = measure_verdict(k, v, b, is_windows=os.name == "nt", is_windows_target_host=is_windows_target_host)
        bad += failed
        print(f"{k:28} {'' if v is None else v:>10} {'' if b is None else b:>10}  {verdict}")
    hidden = {k: v for k, v in vals.items() if k.startswith("hidden_lazer_doc_lines.")}
    if hidden:
        print("informational only (no budget, not a verdict): lines hidden by a whole-file `//! lazer:` doc")
        for k in sorted(hidden):
            print(f"{k:28} {hidden[k]:>10}")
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
