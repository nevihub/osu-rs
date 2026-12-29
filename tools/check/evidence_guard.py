#!/usr/bin/env python3
"""Evidence guard: unified-diff gate and private nextest/list verification.

Diff gate:
    python3 -I tools/check/evidence_guard.py diff [DIFF] [--author NAME] [--review REVIEW.json] [--json]
    git diff | python3 -I tools/check/evidence_guard.py diff --author NAME

Private nextest/list verification:
    python3 -I tools/check/evidence_guard.py verify-private --inventory LIST.json --results RUN.jsonl --crate CRATE [...] [--list needs-reference-data.txt] [--json]

Exit codes: 0 accepted, 1 blocked/unverified, 2 usage or malformed input.
"""
from __future__ import annotations

import argparse
import ast
import hashlib
import hmac
import json
import re
import sys
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_NEEDS_LIST = Path(__file__).resolve().parents[1] / "ci" / "needs-reference-data.txt"
REVIEW_SCHEMA = "osu-rs/evidence-review/v1"
REVIEW_FIELDS = frozenset({"schema", "author", "reviewer", "diff_sha256", "verdict", "findings", "notes"})
REVIEW_ALIASES = frozenset({"self", "me", "author", "same", "self-review", "self review"})


class GuardInputError(ValueError):
    """Malformed input that cannot be checked safely."""


@dataclass(frozen=True)
class DiffLine:
    tag: str
    text: str
    old_lineno: int | None
    new_lineno: int | None


@dataclass
class Hunk:
    old_start: int
    old_count: int
    new_start: int
    new_count: int
    lines: list[DiffLine] = field(default_factory=list)


@dataclass
class FileDiff:
    old_path: str | None
    new_path: str | None
    hunks: list[Hunk] = field(default_factory=list)
    binary: bool = False
    new_file: bool = False
    deleted_file: bool = False
    renamed: bool = False
    mode_change: bool = False

    @property
    def path(self) -> str:
        return self.new_path or self.old_path or ""

    @property
    def change(self) -> str:
        if self.new_file:
            return "added"
        if self.deleted_file:
            return "deleted"
        if self.renamed:
            return "renamed"
        return "modified"


@dataclass(frozen=True)
class Violation:
    code: str
    path: str
    line: str
    message: str

    def as_dict(self) -> dict[str, str]:
        return {"code": self.code, "path": self.path, "line": self.line, "message": self.message}


@dataclass(frozen=True)
class TestId:
    binary_id: str
    test_name: str


@dataclass
class Inventory:
    tests: dict[TestId, bool]
    packages: dict[str, str]
    binary_names: dict[str, str]
    by_normalized: dict[tuple[str, str], list[TestId]]

    def canonical_test(self, test_id: TestId) -> TestId | None:
        if test_id in self.tests:
            return test_id
        matches = self.by_normalized.get((_normalize_crate(test_id.binary_id), test_id.test_name), [])
        if len(matches) == 1:
            return matches[0]
        return None


@dataclass
class RunResults:
    outcomes: dict[TestId, str]
    terminal_events: list[tuple[TestId, str]]
    failed_suites: int
    test_events: int


def _unquote_path(raw: str) -> str:
    if len(raw) >= 2 and raw[0] == raw[-1] == '"':
        try:
            value = ast.literal_eval(raw)
        except (SyntaxError, ValueError):
            return raw[1:-1]
        if isinstance(value, str):
            return value
    return raw


def _split_quoted_tokens(text: str) -> list[str]:
    tokens: list[str] = []
    i = 0
    while i < len(text):
        while i < len(text) and text[i].isspace():
            i += 1
        if i >= len(text):
            break
        if text[i] == '"':
            start = i
            i += 1
            escaped = False
            while i < len(text):
                ch = text[i]
                if escaped:
                    escaped = False
                elif ch == "\\":
                    escaped = True
                elif ch == '"':
                    i += 1
                    break
                i += 1
            tokens.append(text[start:i])
        else:
            start = i
            while i < len(text) and not text[i].isspace():
                i += 1
            tokens.append(text[start:i])
    return tokens


def _parse_git_header(rest: str) -> tuple[str | None, str | None]:
    rest = rest.strip()
    if not rest:
        return None, None
    if rest.startswith('"'):
        tokens = _split_quoted_tokens(rest)
        if len(tokens) >= 2:
            return _unquote_path(tokens[0]), _unquote_path(tokens[1])
        return None, None
    if rest.startswith("a/"):
        marker = rest.find(" b/")
        if marker != -1:
            return rest[:marker], rest[marker + 1 :]
    parts = rest.split(" ", 1)
    if len(parts) == 2:
        return parts[0], parts[1]
    return None, None


def _header_path(raw: str) -> tuple[str | None, bool]:
    raw = raw.strip()
    if not raw:
        return None, False
    if raw.startswith('"'):
        tokens = _split_quoted_tokens(raw)
        path = _unquote_path(tokens[0]) if tokens else ""
    else:
        path = raw.split("\t", 1)[0].strip()
    if path == "/dev/null":
        return None, True
    return path, False


def _clean_path(path: str | None, side: str) -> str | None:
    if path is None:
        return None
    path = path.replace("\\", "/")
    if path == "/dev/null":
        return None
    if side == "old" and path.startswith("a/"):
        path = path[2:]
    elif side == "new" and path.startswith("b/"):
        path = path[2:]
    while path.startswith("./"):
        path = path[2:]
    return path


_HUNK_RE = re.compile(r"^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@")


def parse_unified_diff(text: str) -> list[FileDiff]:
    lines = text.splitlines()
    files: list[FileDiff] = []
    current: FileDiff | None = None
    current_git = False
    awaiting_pm = False
    in_binary_patch = False

    def finish() -> None:
        nonlocal current, current_git, awaiting_pm
        if current is not None:
            if current.old_path is not None or current.new_path is not None or current.hunks or current.binary:
                files.append(current)
            current = None
            current_git = False
            awaiting_pm = False

    i = 0
    while i < len(lines):
        line = lines[i]
        if in_binary_patch:
            if line.startswith("diff --git "):
                in_binary_patch = False
            elif line.startswith("--- ") and i + 1 < len(lines) and lines[i + 1].startswith("+++ "):
                in_binary_patch = False
            else:
                i += 1
                continue
        if line.startswith("diff --git "):
            finish()
            old_raw, new_raw = _parse_git_header(line[len("diff --git ") :])
            current = FileDiff(_clean_path(old_raw, "old"), _clean_path(new_raw, "new"))
            current_git = True
            awaiting_pm = True
            i += 1
            continue
        if line.startswith("--- "):
            if current is None or (
                not awaiting_pm
                and (current.old_path is not None or current.new_path is not None or current.hunks or current.binary)
            ):
                finish()
                current = FileDiff(None, None)
                current_git = False
            assert current is not None
            path, devnull = _header_path(line[4:])
            current.old_path = _clean_path(path, "old")
            if devnull:
                current.new_file = True
            awaiting_pm = True
            i += 1
            continue
        if line.startswith("+++ "):
            if current is None:
                current = FileDiff(None, None)
                current_git = False
            path, devnull = _header_path(line[4:])
            current.new_path = _clean_path(path, "new")
            if devnull:
                current.deleted_file = True
            awaiting_pm = False
            i += 1
            continue
        if line.startswith("@@"):
            if current is None:
                raise GuardInputError(f"hunk without a file header at diff line {i + 1}")
            match = _HUNK_RE.match(line)
            if not match:
                raise GuardInputError(f"malformed hunk header at diff line {i + 1}: {line!r}")
            old_start = int(match.group(1))
            old_count = int(match.group(2)) if match.group(2) is not None else 1
            new_start = int(match.group(3))
            new_count = int(match.group(4)) if match.group(4) is not None else 1
            hunk = Hunk(old_start, old_count, new_start, new_count)
            old_left, new_left = old_count, new_count
            old_no, new_no = old_start, new_start
            j = i + 1
            while old_left > 0 or new_left > 0:
                if j >= len(lines):
                    raise GuardInputError(f"truncated hunk for {current.path} starting at diff line {i + 1}")
                raw = lines[j]
                if raw.startswith("\\ No newline"):
                    j += 1
                    continue
                if raw == "":
                    tag, body = " ", ""
                else:
                    tag, body = raw[0], raw[1:]
                if tag == " ":
                    if old_left <= 0 or new_left <= 0:
                        raise GuardInputError(f"hunk context count exceeded at diff line {j + 1}")
                    hunk.lines.append(DiffLine(tag, body, old_no, new_no))
                    old_no += 1
                    new_no += 1
                    old_left -= 1
                    new_left -= 1
                elif tag == "-":
                    if old_left <= 0:
                        raise GuardInputError(f"hunk removal count exceeded at diff line {j + 1}")
                    hunk.lines.append(DiffLine(tag, body, old_no, None))
                    old_no += 1
                    old_left -= 1
                elif tag == "+":
                    if new_left <= 0:
                        raise GuardInputError(f"hunk addition count exceeded at diff line {j + 1}")
                    hunk.lines.append(DiffLine(tag, body, None, new_no))
                    new_no += 1
                    new_left -= 1
                else:
                    raise GuardInputError(f"malformed hunk line {j + 1}: {raw!r}")
                j += 1
            while j < len(lines) and lines[j].startswith("\\ No newline"):
                j += 1
            current.hunks.append(hunk)
            i = j
            continue
        if line.startswith("new file mode "):
            if current is None:
                current = FileDiff(None, None)
            current.new_file = True
        elif line.startswith("deleted file mode "):
            if current is None:
                current = FileDiff(None, None)
            current.deleted_file = True
        elif line.startswith("old mode ") or line.startswith("new mode "):
            if current is not None:
                current.mode_change = True
        elif line.startswith("rename from "):
            if current is None:
                current = FileDiff(None, None)
            current.renamed = True
            current.old_path = _clean_path(_unquote_path(line[len("rename from ") :].strip()), "old")
        elif line.startswith("rename to "):
            if current is None:
                current = FileDiff(None, None)
            current.renamed = True
            current.new_path = _clean_path(_unquote_path(line[len("rename to ") :].strip()), "new")
        elif line.startswith("copy from ") or line.startswith("copy to "):
            if current is not None:
                current.renamed = True
        elif line.startswith("Binary files ") or line.startswith("GIT binary patch"):
            if current is not None:
                current.binary = True
            if line.startswith("GIT binary patch"):
                in_binary_patch = True
        elif line.startswith("diff --cc ") or line.startswith("diff --combined "):
            raise GuardInputError(f"combined diffs are not supported: {line!r}")
        i += 1

    finish()
    if not files and text.strip():
        raise GuardInputError("input is not a unified diff with file headers")
    return files


def _normal_path(path: str | None) -> str:
    return path.replace("\\", "/") if path else ""


def _normalize_crate(name: str) -> str:
    return name.replace("-", "_")


def _code_suffix(path: str) -> str:
    return Path(path).suffix.lower()


def _strip_line_comment(line: str, marker: str, *, single_quotes: bool) -> str:
    quote: str | None = None
    escaped = False
    i = 0
    while i < len(line):
        ch = line[i]
        if quote is not None:
            if escaped:
                escaped = False
            elif ch == "\\" and quote == '"':
                escaped = True
            elif ch == quote:
                quote = None
        else:
            if ch == '"' or (single_quotes and ch == "'"):
                quote = ch
            elif line.startswith(marker, i):
                return line[:i]
        i += 1
    return line


def _code_text(line: str, suffix: str) -> str:
    if suffix in {".md", ".markdown", ".rst", ".txt", ".lock", ".png", ".jpg", ".jpeg", ".bin"}:
        return ""
    if suffix == ".rs":
        stripped = line.lstrip()
        if stripped.startswith(("//", "/*", "*")):
            return ""
        return _strip_line_comment(line, "//", single_quotes=False)
    if suffix in {".py", ".sh", ".bash", ".zsh", ".toml", ".yml", ".yaml", ".ps1"}:
        stripped = line.lstrip()
        if stripped.startswith("#"):
            return ""
        return _strip_line_comment(line, "#", single_quotes=suffix == ".py")
    return line


def _is_test_path(path: str) -> bool:
    p = _normal_path(path)
    if not p:
        return False
    name = p.rsplit("/", 1)[-1]
    parts = p.split("/")
    if p.startswith("crates/") and len(parts) >= 3:
        if "tests" in parts[2:] and name.endswith((".rs", ".py", ".sh")):
            return True
        if name.endswith(".rs") and (
            name.endswith("_tests.rs")
            or name.endswith("_test.rs")
            or name == "tests.rs"
            or name.startswith("test_")
        ):
            return True
    if p.startswith("tools/"):
        if name.startswith("test_") and name.endswith((".py", ".sh")):
            return True
        if name.endswith("_test.py"):
            return True
        if "tests" in parts and name.endswith((".py", ".rs")):
            return True
    return False


def _is_guard_path(path: str) -> bool:
    p = _normal_path(path)
    if p in {"tools/check/evidence_guard.py", "tools/check/test_evidence_guard.py", "tools/check/evidence.md"}:
        return True
    if p.startswith("tools/test-support/"):
        return True
    if p.startswith("tools/check/test_") and p.endswith(".py"):
        return True
    if p.startswith("tools/verify/") or p in {"tools/check/real-setup.sh", "tools/check/architecture.py", "tools/check/safety.py", "tools/orch/check-merge.sh"}:
        return True
    return False


def _is_evidence_tool_path(path: str) -> bool:
    p = _normal_path(path)
    if p.startswith(
        (
            "tools/ui-compare/",
            "tools/audio-compare/",
            "tools/video-compare/",
            "tools/differential/",
            "tools/lazer-oracle/",
        )
    ):
        return True
    if p.startswith("crates/") and "/check/" in p:
        return True
    if p.startswith("crates/") and "/src/" in p:
        name = p.rsplit("/", 1)[-1]
        if "golden" in name or "oracle" in name:
            return True
    return False


def _is_ci_path(path: str) -> bool:
    p = _normal_path(path)
    return p.startswith(".github/workflows/") or p.startswith("tools/ci/") or p.startswith("tools/orch/")


def _is_reference_list_path(path: str) -> bool:
    return _normal_path(path) == "tools/ci/needs-reference-data.txt"


def _is_test_config_path(path: str) -> bool:
    return _normal_path(path) == ".config/nextest.toml"


def _is_budget_path(path: str) -> bool:
    return "budget" in _normal_path(path).rsplit("/", 1)[-1].lower()


def _is_lock_path(path: str) -> bool:
    p = _normal_path(path)
    name = p.rsplit("/", 1)[-1]
    return name == "Cargo.lock" or name.endswith(".lock") or p == "tools/differential/fixtures.sha256"


def _is_fixture_path(path: str) -> bool:
    p = _normal_path(path)
    if not p:
        return False
    parts = p.split("/")
    name = parts[-1]
    lower = name.lower()
    if p.startswith("reference/"):
        return True
    if any(part in {"fixtures", "fixture", "golden", "goldens"} for part in parts):
        return True
    if lower.endswith((".golden", ".snap", ".snapshot")):
        return True
    if p.startswith(("tools/lazer-oracle/scripts/", "tools/bench/sample/")):
        return True
    if p == "tools/differential/live-reports.json":
        return True
    if p.startswith("docs/bench/") and lower.endswith(".json"):
        return True
    if "golden" in lower and not lower.endswith((".rs", ".md")):
        return True
    return False


def _protected_path(path: str) -> bool:
    p = _normal_path(path)
    return bool(
        p
        and (
            _is_guard_path(p)
            or _is_evidence_tool_path(p)
            or _is_ci_path(p)
            or _is_test_config_path(p)
            or _is_budget_path(p)
            or _is_lock_path(p)
            or _is_fixture_path(p)
            or _is_test_path(p)
        )
    )


def _path_violations(fd: FileDiff) -> list[Violation]:
    out: list[Violation] = []
    paths: list[str] = []
    for candidate in (fd.old_path, fd.new_path):
        if candidate and candidate not in paths:
            paths.append(candidate)
    for path in paths:
        if _is_reference_list_path(path):
            out.append(Violation(
                "reference_list.changed", path, "-",
                "needs-reference-data.txt changed; private verification and independent review are required",
            ))
        if _is_guard_path(path):
            out.append(Violation(
                "guard.changed", path, "-",
                "evidence guard, its tests or test support changed; independent review is required",
            ))
        if _is_evidence_tool_path(path):
            out.append(Violation(
                "evidence_tool.changed", path, "-",
                "oracle/comparison evidence tool changed; independent review is required",
            ))
        if _is_ci_path(path):
            out.append(Violation(
                "ci.changed", path, "-",
                "CI or merge-check configuration changed; independent review is required",
            ))
        if _is_test_config_path(path):
            out.append(Violation(
                "test_config.changed", path, "-",
                "nextest configuration changed; independent review is required",
            ))
        if _is_budget_path(path):
            out.append(Violation(
                "budget.changed", path, "-",
                "budget or budget-check file changed; independent review is required",
            ))
        if _is_lock_path(path):
            out.append(Violation(
                "lock.changed", path, "-",
                "lock or fixture-hash file changed; independent review is required",
            ))
        elif _is_fixture_path(path):
            out.append(Violation(
                "fixture.changed", path, "-",
                "fixture/golden data changed; independent review is required",
            ))
        if _is_test_path(path):
            if fd.change == "deleted":
                out.append(Violation("test.removed", path, "-", "test file deleted; independent review is required"))
            elif fd.change == "renamed":
                out.append(Violation("test.weakened", path, "-", "test file renamed; independent review is required"))
            elif fd.binary:
                out.append(Violation("test.weakened", path, "-", "binary test file changed; independent review is required"))
        if fd.mode_change and _protected_path(path):
            out.append(Violation(
                "mode.changed", path, "-",
                "file mode changed on a protected evidence path; independent review is required",
            ))
    return out


RUST_ASSERT_RE = re.compile(r"\b(?:debug_)?assert(?:_[A-Za-z0-9_]+)?!?\s*\(")
PY_ASSERT_RE = re.compile(
    r"(?:^\s*assert\b|\bself\.assert[A-Za-z0-9_]*\s*\(|\bassert(?:[A-Z][A-Za-z0-9_]*)\s*\(|"
    r"\bself\.fail\s*\(|\bassert_(?:equal|not_equal|true|false|almost_equal|raises|is|in|greater|less)\w*\s*\(|"
    r"\bpytest\.raises\s*\(|\bnp\.testing\.assert\w*\s*\()"
)
TEST_FAILURE_RE = re.compile(r"\b(?:panic!|unreachable!|todo!|unimplemented!)\s*\(|^\s*return\s+Err\s*\(")
TEST_ATTR_RE = re.compile(
    r"^\s*#\s*\[\s*(?:(?:[A-Za-z_][A-Za-z0-9_]*::)?(?:test|rstest|test_case)\b|test_case\s*\()"
)
TEST_CFG_RE = re.compile(r"^\s*#!?\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]")
SHOULD_PANIC_RE = re.compile(r"^\s*#!?\s*\[\s*should_panic\b")
IGNORE_ATTR_RE = re.compile(r"^\s*#\s*\[\s*(?:cfg_attr\s*\([^]]*,\s*)?ignore\b")
DEFINED_SKIP_LINE_RES = [
    re.compile(r"\bskipped!\s*\("),
    re.compile(r"\bOSU_RS_ALLOW_SKIP\b"),
    re.compile(r"\bSKIPPED\s*:"),
    re.compile(r"^\s*(?:skip|skip_test|skip_if)\s*=\s*true\b", re.IGNORECASE),
    re.compile(r"@unittest\.skip(?:If|Unless)?\b|\bunittest\.skip(?:If|Unless)?\b|\bself\.skipTest\s*\(|\bpytest\.mark\.skip(?:if)?\b|\bpytest\.skip(?:if)?\s*\(|\bpytest\.importorskip\s*\(|\bunittest\.SkipTest\b"),
    re.compile(r"\bself\.skip\s*\("),
]
DEAD_CODE_RE = re.compile(r"^\s*if\s+(?:false|!\s*true)\b")
EARLY_RETURN_RE = re.compile(r"^\s*return\s*(?:;\s*)?$|^\s*return\s+Ok\(\s*\)\s*;?\s*$")
TEST_FN_RE = re.compile(r"^\s*(?:pub\s+)?(?:async\s+)?fn\s+[A-Za-z_][A-Za-z0-9_]*\s*\(")
TEST_MOD_RE = re.compile(r"^\s*(?:pub\s+)?mod\s+[A-Za-z_][A-Za-z0-9_]*\s*;")
CFG_ADDED_RE = re.compile(r"^\s*#!?\s*\[\s*cfg\s*\(")


def _is_assertion(text: str, suffix: str) -> bool:
    if suffix == ".rs" and RUST_ASSERT_RE.search(text):
        return True
    if suffix == ".py" and PY_ASSERT_RE.search(text):
        return True
    if RUST_ASSERT_RE.search(text) or PY_ASSERT_RE.search(text):
        return True
    if suffix in {".sh", ".bash", ".zsh"} and re.search(r"\bassert(?:ion|_eq|_ne)?\b", text):
        return True
    return False


def _is_trivial_assertion(text: str) -> bool:
    patterns = (
        r"\bassert!\s*\(\s*(?:true|!false|1\s*==\s*1)\b",
        r"\bassert!\s*\([^;]*\|\|\s*true\b",
        r"\bassert!\s*\([^;]*&&\s*false\b",
        r"\bassert_eq!\s*\(\s*([A-Za-z_][A-Za-z0-9_.:]*)\s*,\s*\1\s*[,)]",
        r"^\s*assert\s+(?:True|1(?:\s*==\s*1)?|not\s+False)\s*(?:#.*)?$",
        r"\bself\.assertTrue\s*\(\s*(?:True|1)\s*\)",
    )
    return any(re.search(pattern, text) for pattern in patterns)


def _is_skip_line(text: str) -> bool:
    return bool(IGNORE_ATTR_RE.search(text) or any(pattern.search(text) for pattern in DEFINED_SKIP_LINE_RES))


TOLERANCE_IDENT_RE = re.compile(
    r"(?i)(?:^|[^A-Za-z0-9_])(?:[A-Za-z0-9_]*_)?(?:tol(?:erance)?|rtol|atol)(?![A-Za-z0-9_])"
    r"|\b(?:epsilon|eps|slop|margin|approx(?:imate(?:ly)?)?|within|allclose|isclose|"
    r"assertalmostequal|assert_relative_eq|assert_abs_diff_eq)\b"
)
TOLERANCE_CMP_RE = re.compile(
    r"\.abs\(\)\s*(?:<=?|<|>|>=)\s*(?:[0-9]|[A-Za-z_][A-Za-z0-9_.:]*)"
    r"|(?:diff|error|delta|distance)\s*(?:<=?|<|>|>=)\s*(?:[0-9]|[A-Za-z_][A-Za-z0-9_.:]*)"
)
NUMBER_RE = re.compile(r"(?<![A-Za-z0-9_])(?:-?(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][+-]?\d+)?)")


def _tolerance_related(text: str) -> bool:
    return bool(TOLERANCE_IDENT_RE.search(text) or TOLERANCE_CMP_RE.search(text))


def _numbers(text: str) -> list[float]:
    values: list[float] = []
    for match in NUMBER_RE.finditer(text):
        try:
            values.append(float(match.group(0)))
        except ValueError:
            pass
    return values


def _tolerance_increased(old_text: str, new_text: str) -> bool:
    old = sorted(_numbers(old_text))
    new = sorted(_numbers(new_text))
    if not old or not new:
        return False
    if len(old) == len(new):
        return any(n > o * (1.0 + 1e-12) for o, n in zip(old, new))
    return max(new) > max(old)


CI_REMOVED_RE = re.compile(
    r"(?:cargo\s+(?:nextest|test|clippy)|run_tests\.py|--doc\b|-D\s+warnings|--locked\b|"
    r"fixtures\.py|bloat-budget|speed-budget|real-setup)"
)
CI_ADDED_RE = re.compile(
    r"(?:continue-on-error\s*:\s*true\b|if\s*:\s*(?:false|\$\{\{\s*false\s*\}\})|"
    r"\|\|\s*(?:true|exit\s+0)\b|--(?:skip|exclude|no-run)\b|paths-ignore\s*:|branches-ignore\s*:)"
)
RUNNER_REMOVED_RE = re.compile(
    r"(?:filterset|read_list|default-filter|--workspace|cargo.*nextest|OSU_RS_ALLOW_SKIP|env\s*=)"
)
RUNNER_ADDED_RE = re.compile(
    r"(?:default-filter|--(?:skip|exclude|no-run)\b|OSU_RS_ALLOW_SKIP|\btests\.pop\b|\btests\.discard\b)"
)
MERGE_REMOVED_RE = re.compile(
    r"(?:cargo\s+clippy|cargo\s+nextest|-D\s+warnings|fixtures\.py|bloat-budget|real-setup|"
    r"speed-budget|unset\s+OSU_RS_ALLOW_SKIP|exit\s+1|FAILURES=)"
)
MERGE_ADDED_RE = re.compile(r"(?:\|\|\s*(?:true|exit\s+0)\b|OSU_RS_ALLOW_SKIP|--(?:skip|exclude|no-run)\b)")
BUDGET_JSON_LINE_RE = re.compile(
    r'^\s*"([^"]+)"\s*:\s*(-?(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][+-]?\d+)?)\s*,?\s*$'
)


def _budget_key_relevant(name: str, key: str) -> bool:
    if key.startswith("_") or key in {"min10", "median10", "max10", "unit"}:
        return False
    if name == "speed-budgets.json":
        return key in {"budget", "margin_pct"}
    return True


def _scan_reference_list(fd: FileDiff) -> list[Violation]:
    out: list[Violation] = []
    for hunk in fd.hunks:
        for line in hunk.lines:
            if line.tag not in {"-", "+"}:
                continue
            text = line.text.split("#", 1)[0].strip()
            if not text:
                continue
            parts = text.split()
            loc = f"old:{line.old_lineno}" if line.tag == "-" else f"new:{line.new_lineno}"
            if len(parts) != 2:
                out.append(Violation("reference_list.malformed", fd.path, loc, f"malformed needs-reference-data entry: {line.text!r}"))
                continue
            binary, test = parts
            if line.tag == "+":
                out.append(Violation(
                    "ci.exclusion", fd.path, loc,
                    f"excludes {binary} {test} from public CI; verify with private mode and independent review",
                ))
            else:
                out.append(Violation(
                    "reference_list.changed", fd.path, loc,
                    f"removes {binary} {test} from needs-reference-data.txt; independent review is required",
                ))
    return out


def _scan_budget_lines(fd: FileDiff, name: str) -> list[Violation]:
    out: list[Violation] = []
    for hunk in fd.hunks:
        removed: dict[str, list[tuple[int, float]]] = {}
        added: dict[str, list[tuple[int, float]]] = {}
        for line in hunk.lines:
            if line.tag not in {"-", "+"}:
                continue
            match = BUDGET_JSON_LINE_RE.match(line.text)
            if not match:
                continue
            key = match.group(1)
            if not _budget_key_relevant(name, key):
                continue
            value = float(match.group(2))
            loc_no = line.old_lineno if line.tag == "-" else line.new_lineno
            target = removed if line.tag == "-" else added
            target.setdefault(key, []).append((loc_no or 0, value))
        for key in sorted(set(removed) | set(added)):
            olds = removed.get(key, [])
            news = added.get(key, [])
            if olds and news:
                if len(olds) != len(news):
                    out.append(Violation("budget.changed", fd.path, f"new:{news[0][0]}", f"budget {key} changed"))
                    continue
                for (old_no, old_val), (new_no, new_val) in zip(olds, news):
                    if new_val > old_val:
                        out.append(Violation(
                            "budget.increased", fd.path, f"new:{new_no}",
                            f"budget {key} increased from {old_val:g} to {new_val:g}",
                        ))
                    elif new_val != old_val:
                        out.append(Violation(
                            "budget.changed", fd.path, f"new:{new_no}",
                            f"budget {key} changed from {old_val:g} to {new_val:g}",
                        ))
            elif olds:
                out.append(Violation("budget.removed", fd.path, f"old:{olds[0][0]}", f"budget {key} removed"))
            else:
                out.append(Violation("budget.added", fd.path, f"new:{news[0][0]}", f"budget {key} added"))
    return out


def _scan_ci_content(fd: FileDiff) -> list[Violation]:
    out: list[Violation] = []
    path = _normal_path(fd.path)
    suffix = _code_suffix(path)
    if _is_reference_list_path(path):
        out.extend(_scan_reference_list(fd))
    for hunk in fd.hunks:
        for line in hunk.lines:
            code = _code_text(line.text, suffix).strip()
            if not code:
                continue
            loc = f"old:{line.old_lineno}" if line.tag == "-" else f"new:{line.new_lineno}"
            if path.startswith(".github/workflows/"):
                if line.tag == "-" and CI_REMOVED_RE.search(code):
                    out.append(Violation("ci.exclusion", path, loc, f"removes a test/lint command from CI: {line.text.strip()}"))
                elif line.tag == "+" and CI_ADDED_RE.search(code):
                    out.append(Violation("ci.exclusion", path, loc, f"weakens or excludes CI checks: {line.text.strip()}"))
            elif path == "tools/ci/run_tests.py":
                if line.tag == "-" and RUNNER_REMOVED_RE.search(code):
                    out.append(Violation("ci.exclusion", path, loc, f"changes public test-runner filtering or env handling: {line.text.strip()}"))
                elif line.tag == "+" and RUNNER_ADDED_RE.search(code):
                    out.append(Violation("ci.exclusion", path, loc, f"weakens public test-runner filtering: {line.text.strip()}"))
            elif path == "tools/orch/check-merge.sh":
                if line.tag == "-" and MERGE_REMOVED_RE.search(code):
                    out.append(Violation("ci.exclusion", path, loc, f"removes a merge check: {line.text.strip()}"))
                elif line.tag == "+" and MERGE_ADDED_RE.search(code):
                    out.append(Violation("ci.exclusion", path, loc, f"weakens merge checks: {line.text.strip()}"))
            elif _is_test_config_path(path):
                if line.tag == "-" and re.search(r"threads-required|slow-timeout|terminate-after|retries\s*=\s*0", code):
                    out.append(Violation("test_config.weakened", path, loc, f"removes or changes nextest safeguard: {line.text.strip()}"))
                elif line.tag == "+" and (re.search(r"retries\s*=\s*[1-9]", code) or re.search(r"default-filter\s*=", code)):
                    out.append(Violation("test_config.weakened", path, loc, f"weakens nextest isolation or excludes tests: {line.text.strip()}"))
            elif path == "Cargo.toml":
                if line.tag == "+" and re.search(r"^\s*(?:autotests\s*=\s*false|harness\s*=\s*false)\b", code):
                    out.append(Violation("test.weakened", path, loc, f"disables test discovery/harness in Cargo.toml: {line.text.strip()}"))
                elif line.tag == "-" and re.search(r"^\s*\[\[test\]\]", code):
                    out.append(Violation("test.removed", path, loc, "removes a Cargo test target"))
            elif path.startswith("tools/check/") and line.tag == "+" and re.search(
                r"\|\|\s*(?:true|exit\s+0)\b|--(?:skip|exclude|no-run)\b", code
            ):
                out.append(Violation("guard.weakened", path, loc, f"weakens required check script: {line.text.strip()}"))
    return out


def _dedupe(violations: list[Violation]) -> list[Violation]:
    seen: set[tuple[str, str, str, str]] = set()
    out: list[Violation] = []
    for violation in violations:
        key = (violation.code, violation.path, violation.line, violation.message)
        if key not in seen:
            seen.add(key)
            out.append(violation)
    return out


def _scan_file_content(fd: FileDiff) -> list[Violation]:
    out: list[Violation] = []
    path = _normal_path(fd.path)
    suffix = _code_suffix(path)
    test_path = _is_test_path(path)
    if fd.binary:
        return out
    for hunk in fd.hunks:
        removed = [(line, _code_text(line.text, suffix)) for line in hunk.lines if line.tag == "-"]
        added = [(line, _code_text(line.text, suffix)) for line in hunk.lines if line.tag == "+"]
        removed = [(line, code) for line, code in removed if code.strip()]
        added = [(line, code) for line, code in added if code.strip()]
        hunk_has_test_attr = any(
            line.tag in {" ", "+"} and TEST_ATTR_RE.match(_code_text(line.text, suffix).strip())
            for line in hunk.lines
        )
        in_test_context = test_path or hunk_has_test_attr

        assertion_old_lines: set[int | None] = set()
        attr_old_lines: set[int | None] = set()
        for line, code in removed:
            stripped = code.strip()
            if TEST_ATTR_RE.match(stripped):
                attr_old_lines.add(line.old_lineno)
                out.append(Violation(
                    "test.removed", path, f"old:{line.old_lineno}",
                    f"removes test attribute: {line.text.strip()}",
                ))
            elif TEST_CFG_RE.match(stripped):
                attr_old_lines.add(line.old_lineno)
                out.append(Violation(
                    "test.weakened", path, f"old:{line.old_lineno}",
                    "removes a cfg(test) gate",
                ))
            elif SHOULD_PANIC_RE.match(stripped):
                attr_old_lines.add(line.old_lineno)
                out.append(Violation(
                    "test.weakened", path, f"old:{line.old_lineno}",
                    "removes a should_panic expectation",
                ))
        for line, code in removed:
            if _is_assertion(code, suffix) or (in_test_context and TEST_FAILURE_RE.search(code)):
                assertion_old_lines.add(line.old_lineno)
                out.append(Violation(
                    "assertion.removed", path, f"old:{line.old_lineno}",
                    f"removes an assertion/failure check: {line.text.strip()}",
                ))
        for line, code in added:
            if _is_trivial_assertion(code):
                out.append(Violation(
                    "assertion.weakened", path, f"new:{line.new_lineno}",
                    f"adds a trivial/weakened assertion: {line.text.strip()}",
                ))

        for line, code in added:
            if _is_skip_line(code):
                out.append(Violation(
                    "skip.added", path, f"new:{line.new_lineno}",
                    f"adds a skip/ignore: {line.text.strip()}",
                ))
                continue
            if in_test_context and DEAD_CODE_RE.search(code):
                out.append(Violation(
                    "skip.dead_code", path, f"new:{line.new_lineno}",
                    f"adds dead code in a test: {line.text.strip()}",
                ))
            if in_test_context and EARLY_RETURN_RE.search(code):
                out.append(Violation(
                    "skip.early_return", path, f"new:{line.new_lineno}",
                    f"adds an early return in a test: {line.text.strip()}",
                ))
            if in_test_context and CFG_ADDED_RE.search(code) and not TEST_CFG_RE.match(code):
                out.append(Violation(
                    "test.cfg_added", path, f"new:{line.new_lineno}",
                    f"adds a cfg gate in a test: {line.text.strip()}",
                ))

        if suffix not in {".json", ".lock"}:
            tol_removed = [(line, code) for line, code in removed if _tolerance_related(code)]
            tol_added = [(line, code) for line, code in added if _tolerance_related(code)]
            if tol_removed:
                first_line = tol_removed[0][0]
                if tol_added:
                    increased = _tolerance_increased(
                        " ".join(code for _, code in tol_removed),
                        " ".join(code for _, code in tol_added),
                    )
                    code_name = "tolerance.weakened" if increased else "tolerance.changed"
                    out.append(Violation(
                        code_name, path, f"old:{first_line.old_lineno}",
                        "tolerance or approximate comparison changed; independent review is required",
                    ))
                else:
                    out.append(Violation(
                        "tolerance.removed", path, f"old:{first_line.old_lineno}",
                        "removes a tolerance/approximate comparison; independent review is required",
                    ))
            elif tol_added and (
                test_path
                or _is_evidence_tool_path(path)
                or _is_guard_path(path)
                or _is_ci_path(path)
                or _is_budget_path(path)
            ):
                first_line = tol_added[0][0]
                out.append(Violation(
                    "tolerance.added", path, f"new:{first_line.new_lineno}",
                    "adds a tolerance or approximate comparison; independent review is required",
                ))

        if _is_budget_path(path) and suffix == ".json":
            out.extend(_scan_budget_lines(fd, path.rsplit("/", 1)[-1].lower()))

        if in_test_context:
            for line, code in removed:
                stripped = code.strip()
                if not stripped or line.old_lineno in assertion_old_lines or line.old_lineno in attr_old_lines:
                    continue
                if _is_skip_line(stripped):
                    continue
                if stripped.startswith(("use ", "pub use ", "extern crate ")):
                    continue
                if stripped in {"}", "});", "},", ")", "];", "};", "]"}:
                    continue
                if TEST_FN_RE.match(stripped) or TEST_MOD_RE.match(stripped):
                    out.append(Violation(
                        "test.removed", path, f"old:{line.old_lineno}",
                        f"removes a test function or module: {line.text.strip()}",
                    ))
                    continue
                if stripped.startswith("#["):
                    continue
                if TEST_FAILURE_RE.search(stripped):
                    out.append(Violation(
                        "test.weakened", path, f"old:{line.old_lineno}",
                        f"removes a test failure check: {line.text.strip()}",
                    ))
                    continue
                out.append(Violation(
                    "test.weakened", path, f"old:{line.old_lineno}",
                    f"removes test code: {line.text.strip()}",
                ))
    return _dedupe(out)


def scan_diff_files(files: list[FileDiff]) -> list[Violation]:
    out: list[Violation] = []
    for fd in files:
        out.extend(_path_violations(fd))
        out.extend(_scan_file_content(fd))
        out.extend(_scan_ci_content(fd))
    return _dedupe(out)


def _normalize_actor(value: str) -> str:
    return " ".join(value.strip().casefold().split())


def validate_review(review: Any, diff_sha: str, author: str | None) -> list[str]:
    errors: list[str] = []
    if not isinstance(review, dict):
        return ["review must be a JSON object"]
    unknown = sorted(set(review) - REVIEW_FIELDS)
    if unknown:
        errors.append(f"unsupported review field(s): {', '.join(unknown)}")
    required = ("schema", "author", "reviewer", "diff_sha256", "verdict")
    for key in required:
        if key not in review:
            errors.append(f"review missing required field: {key}")
        elif not isinstance(review[key], str) or not review[key].strip():
            errors.append(f"review field {key} must be a non-empty string")
    if errors:
        return errors
    if review["schema"] != REVIEW_SCHEMA:
        errors.append(f"review schema must be {REVIEW_SCHEMA!r}")
    if author is None or not str(author).strip():
        errors.append("--author is required with --review to prove reviewer independence")
    review_author = review["author"]
    reviewer = review["reviewer"]
    norm_author = _normalize_actor(review_author)
    norm_reviewer = _normalize_actor(reviewer)
    if author is not None and _normalize_actor(str(author)) != norm_author:
        errors.append("review author does not match --author")
    if norm_author in REVIEW_ALIASES or norm_reviewer in REVIEW_ALIASES:
        errors.append("generic actor names are not accepted for independent review")
    author_tokens = set(re.findall(r"[a-z0-9]+", norm_author))
    reviewer_tokens = set(re.findall(r"[a-z0-9]+", norm_reviewer))
    same_identity = norm_author == norm_reviewer or (
        len(norm_author) >= 3 and bool(author_tokens & reviewer_tokens)
    ) or "self" in reviewer_tokens
    if same_identity or (author is not None and _normalize_actor(str(author)) == norm_reviewer):
        errors.append("reviewer must be independent of the author (self-approval is not allowed)")
    if review["verdict"].strip().casefold() != "approved":
        errors.append("review verdict must be 'approved'")
    claimed = review["diff_sha256"].strip().lower()
    if not re.fullmatch(r"[0-9a-f]{64}", claimed):
        errors.append("review diff_sha256 must be a 64-character lowercase hex SHA-256")
    elif not hmac.compare_digest(claimed, diff_sha):
        errors.append("review diff_sha256 does not match the exact diff (stale review)")
    findings = review.get("findings", [])
    if not isinstance(findings, list):
        errors.append("review findings must be a list")
    else:
        for index, finding in enumerate(findings):
            if not isinstance(finding, dict):
                errors.append(f"review findings[{index}] must be an object")
                continue
            severity = str(finding.get("severity", "")).strip().casefold()
            blocking = finding.get("blocking") is True or severity in {"blocker", "blocking", "critical"}
            if blocking and finding.get("resolved") is not True:
                errors.append(f"review findings[{index}] is an unresolved blocker")
            if finding.get("resolved") is False:
                errors.append(f"review findings[{index}] is unresolved")
    notes = review.get("notes")
    if notes is not None and not isinstance(notes, str):
        errors.append("review notes must be a string")
    return errors


def evaluate_diff(diff_bytes: bytes, *, author: str | None = None, review: Any = None) -> dict[str, Any]:
    try:
        text = diff_bytes.decode("utf-8")
    except UnicodeDecodeError as exc:
        raise GuardInputError(f"diff is not valid UTF-8: {exc}") from exc
    files = parse_unified_diff(text)
    violations = scan_diff_files(files)
    diff_sha = hashlib.sha256(diff_bytes).hexdigest()
    review_required = bool(violations)
    review_errors: list[str] = []
    supplied = review is not None
    accepted = False
    if supplied:
        review_errors = validate_review(review, diff_sha, author)
        accepted = not review_errors
    elif review_required:
        review_errors = [
            f"independent review is required for this diff; bind it to diff_sha256 {diff_sha} "
            f"with reviewer != author"
        ]
    ok = accepted if supplied else not review_required
    return {
        "mode": "diff",
        "ok": ok,
        "diff_sha256": diff_sha,
        "files": [fd.path for fd in files],
        "file_count": len(files),
        "violations": [violation.as_dict() for violation in violations],
        "review": {
            "required": review_required,
            "supplied": supplied,
            "accepted": accepted,
            "author": author,
            "reviewer": review.get("reviewer") if isinstance(review, dict) else None,
            "errors": review_errors,
        },
    }


def _add_test(tests: dict[TestId, bool], test_id: TestId, ignored: bool, source: str) -> None:
    if test_id in tests:
        raise GuardInputError(f"duplicate test in inventory ({source}): {test_id.binary_id} {test_id.test_name}")
    tests[test_id] = ignored


def parse_inventory_json(text: str) -> Inventory:
    try:
        data = json.loads(text)
    except json.JSONDecodeError as exc:
        raise GuardInputError(f"inventory is not valid JSON: {exc.msg} at line {exc.lineno}") from exc
    if not isinstance(data, dict):
        raise GuardInputError("inventory JSON must be an object")
    suites = data.get("rust-suites")
    if not isinstance(suites, dict):
        raise GuardInputError("inventory JSON has no 'rust-suites' object (expected nextest list --message-format json)")
    tests: dict[TestId, bool] = {}
    packages: dict[str, str] = {}
    binary_names: dict[str, str] = {}
    for key, suite in suites.items():
        if not isinstance(suite, dict):
            raise GuardInputError(f"inventory suite {key!r} is not an object")
        binary_id = suite.get("binary-id", suite.get("binary_id", key))
        if not isinstance(binary_id, str) or not binary_id:
            raise GuardInputError(f"inventory suite {key!r} has an invalid binary-id")
        if binary_id != key:
            raise GuardInputError(f"inventory suite key {key!r} does not match binary-id {binary_id!r}")
        package = suite.get("package-name", suite.get("package_name"))
        if package is None:
            package = binary_id.split("::", 1)[0]
        if not isinstance(package, str) or not package:
            raise GuardInputError(f"inventory suite {binary_id!r} has an invalid package-name")
        binary_name = suite.get("binary-name", suite.get("binary_name"))
        if binary_name is None:
            if "::" in binary_id:
                binary_name = binary_id.split("::", 1)[1]
                if binary_name.startswith("bin/"):
                    binary_name = binary_name[4:]
            else:
                binary_name = package.replace("-", "_")
        if not isinstance(binary_name, str) or not binary_name:
            raise GuardInputError(f"inventory suite {binary_id!r} has an invalid binary-name")
        cases = suite.get("testcases")
        if isinstance(cases, dict):
            for name, meta in cases.items():
                if not isinstance(name, str) or not name:
                    raise GuardInputError(f"inventory suite {binary_id!r} has an invalid test name")
                if isinstance(meta, dict):
                    ignored = bool(meta.get("ignored", False))
                elif isinstance(meta, bool):
                    ignored = meta
                elif meta is None:
                    ignored = False
                else:
                    raise GuardInputError(f"inventory testcase {binary_id} {name} has invalid metadata")
                _add_test(tests, TestId(binary_id, name), ignored, key)
        elif isinstance(cases, list):
            for item in cases:
                if isinstance(item, str) and item:
                    _add_test(tests, TestId(binary_id, item), False, key)
                elif isinstance(item, dict):
                    name = item.get("name") or item.get("test-name") or item.get("test_name")
                    if not isinstance(name, str) or not name:
                        raise GuardInputError(f"inventory suite {binary_id!r} has a testcase without a name")
                    _add_test(tests, TestId(binary_id, name), bool(item.get("ignored", False)), key)
                else:
                    raise GuardInputError(f"inventory suite {binary_id!r} has an invalid testcase entry")
        else:
            raise GuardInputError(f"inventory suite {binary_id!r} has no testcases object")
        packages[binary_id] = package
        binary_names[binary_id] = binary_name
    if "test-count" in data:
        count = data["test-count"]
        if not isinstance(count, int) or isinstance(count, bool):
            raise GuardInputError("inventory test-count must be an integer")
        if count != len(tests):
            raise GuardInputError(f"inventory test-count {count} does not match {len(tests)} testcases")
    by_normalized: dict[tuple[str, str], list[TestId]] = {}
    for test_id in tests:
        package = packages[test_id.binary_id]
        binary_name = binary_names[test_id.binary_id]
        aliases = {
            test_id.binary_id,
            f"{package}::{binary_name}",
            f"{package}::{package}",
        }
        seen_aliases: set[str] = set()
        for alias in aliases:
            normalized_alias = _normalize_crate(alias)
            if normalized_alias in seen_aliases:
                continue
            seen_aliases.add(normalized_alias)
            by_normalized.setdefault((normalized_alias, test_id.test_name), []).append(test_id)
    return Inventory(tests, packages, binary_names, by_normalized)


def _split_result_name(name: str, hint: str | None) -> TestId:
    if "$" in name:
        left, right = name.split("$", 1)
        left = re.sub(r"@stress-\d+$", "", left)
        right = re.sub(r"#\d+$", "", right)
        if not left or not right:
            raise GuardInputError(f"invalid nextest libtest-json test name: {name!r}")
        if hint is not None:
            hint_clean = re.sub(r"@stress-\d+$", "", hint)
            if _normalize_crate(hint_clean) != _normalize_crate(left):
                raise GuardInputError(f"result test name binary {left!r} does not match binary_id {hint!r}")
            left = hint_clean
        return TestId(left, right)
    if hint is None:
        raise GuardInputError(f"result test {name!r} has no binary_id and no '$' binary prefix")
    clean_hint = re.sub(r"@stress-\d+$", "", hint)
    clean_name = re.sub(r"#\d+$", "", name)
    if not clean_hint or not clean_name:
        raise GuardInputError(f"invalid nextest result test: {name!r} / {hint!r}")
    return TestId(clean_hint, clean_name)


def parse_results(text: str) -> RunResults:
    text = text.lstrip("\ufeff")
    if not text.strip():
        raise GuardInputError("results file is empty")
    stripped = text.strip()
    events: list[Any] = []
    parsed_whole = False
    if stripped.startswith(("{", "[")):
        try:
            whole = json.loads(stripped)
            parsed_whole = True
        except json.JSONDecodeError:
            whole = None
    else:
        whole = None
    if parsed_whole:
        if isinstance(whole, dict):
            if "rust-suites" in whole:
                raise GuardInputError("results file is a nextest test list, not run results")
            events = [whole]
        elif isinstance(whole, list):
            events = whole
        else:
            raise GuardInputError("results JSON must be an event object or array")
    else:
        for lineno, line in enumerate(text.splitlines(), 1):
            line = line.strip()
            if not line:
                continue
            try:
                events.append(json.loads(line))
            except json.JSONDecodeError as exc:
                raise GuardInputError(f"results line {lineno} is not valid JSON: {exc.msg}") from exc
    outcomes: dict[TestId, str] = {}
    terminal_events: list[tuple[TestId, str]] = []
    failed_suites = 0
    test_events = 0
    terminal_map = {
        "ok": "passed", "passed": "passed", "pass": "passed",
        "failed": "failed", "fail": "failed", "error": "failed", "timeout": "failed",
        "ignored": "ignored", "skipped": "ignored", "skip": "ignored",
    }
    nonterminal = {"started", "start", "running", "slow", "retry", "retrying", "queued", "test-started"}
    for index, event in enumerate(events, 1):
        if not isinstance(event, dict):
            raise GuardInputError(f"result event {index} is not a JSON object")
        event_type = event.get("type")
        if event_type is None:
            raise GuardInputError(f"result event {index} has no type")
        if event_type == "suite":
            suite_event = str(event.get("event", "")).strip().casefold()
            if suite_event in {"failed", "fail"}:
                failed_suites += 1
            continue
        if event_type != "test":
            continue
        event_name = event.get("event")
        if not isinstance(event_name, str) or not event_name:
            raise GuardInputError(f"result test event {index} has no event status")
        evl = event_name.strip().casefold()
        if evl in nonterminal:
            continue
        if evl in {"finished", "finished-test", "test-finished"}:
            sub = event.get("status", event.get("result"))
            if not isinstance(sub, str) or sub.strip().casefold() not in terminal_map:
                raise GuardInputError(f"result test event {index} has unknown finished status: {sub!r}")
            status = terminal_map[sub.strip().casefold()]
        elif evl in terminal_map:
            status = terminal_map[evl]
        else:
            raise GuardInputError(f"unknown nextest test event {event_name!r} at result event {index}")
        name = event.get("name", event.get("test_name", event.get("test")))
        if not isinstance(name, str) or not name:
            raise GuardInputError(f"result test event {index} has no test name")
        hint = event.get("binary_id", event.get("binaryId"))
        if hint is not None and not isinstance(hint, str):
            raise GuardInputError(f"result test event {index} has an invalid binary_id")
        test_id = _split_result_name(name, hint)
        outcomes[test_id] = status
        terminal_events.append((test_id, status))
        test_events += 1
    return RunResults(outcomes, terminal_events, failed_suites, test_events)


def parse_needs_reference_list(text: str) -> list[TestId]:
    entries: list[TestId] = []
    for lineno, line in enumerate(text.splitlines(), 1):
        line = line.split("#", 1)[0].strip()
        if not line:
            continue
        parts = line.split()
        if len(parts) != 2:
            raise GuardInputError(f"needs-reference-data line {lineno} must be '<binary id> <test name>': {line!r}")
        entries.append(TestId(parts[0], parts[1]))
    return entries


def _belongs_to_crate(binary_id: str, requested_norm: set[str], inventory: Inventory) -> bool:
    if _normalize_crate(binary_id.split("::", 1)[0]) in requested_norm:
        return True
    package = inventory.packages.get(binary_id)
    return bool(package and _normalize_crate(package) in requested_norm)


def platform_absences(text: str, inventory_text: str, inventory: Inventory) -> set[TestId]:
    """Only excuse a missing native test with an explicit, opposite Rust cfg."""
    try:
        platforms = json.loads(inventory_text.lstrip("\ufeff"))["rust-build-meta"]["platforms"]
        triple = platforms["host"]["platform"]["triple"]
        if platforms["targets"] or not isinstance(triple, str) or "-" not in triple:
            return set()
    except (KeyError, TypeError):
        return set()
    opposite = "cfg(not(windows))" if "windows" in triple.split("-") else "cfg(windows)"
    absent = set()
    for line in text.splitlines():
        if line.partition("#")[2].strip() == opposite:
            absent.update(t for t in parse_needs_reference_list(line) if t not in inventory.tests)
    return absent


def verify_private(
    inventory_text: str,
    results_text: str,
    list_text: str,
    crates: list[str],
    *,
    list_name: str = "tools/ci/needs-reference-data.txt",
) -> dict[str, Any]:
    requested = [c.strip() for c in crates if isinstance(c, str) and c.strip()]
    if not requested:
        raise GuardInputError("at least one requested crate (--crate) is required; no implicit skip")
    inventory = parse_inventory_json(inventory_text)
    results = parse_results(results_text)
    entries = parse_needs_reference_list(list_text)
    requested_norm = {_normalize_crate(c) for c in requested}
    violations: list[Violation] = []

    known_crates: set[str] = set()
    for binary_id, package in inventory.packages.items():
        known_crates.add(_normalize_crate(package))
        known_crates.add(_normalize_crate(binary_id.split("::", 1)[0]))
    for crate in requested:
        if _normalize_crate(crate) not in known_crates:
            violations.append(Violation(
                "crate.missing", "inventory", "-",
                f"requested crate {crate!r} has no test suite in the nextest inventory",
            ))

    relevant = [entry for entry in entries if _belongs_to_crate(entry.binary_id, requested_norm, inventory)]
    absent = platform_absences(list_text, inventory_text, inventory)
    other_platform = [f"{t.binary_id} {t.test_name}" for t in relevant if t in absent]
    required_unique: list[TestId] = []
    seen: set[TestId] = set()
    for entry in relevant:
        if entry in seen:
            violations.append(Violation(
                "list.duplicate", list_name, "-",
                f"duplicate needs-reference-data entry: {entry.binary_id} {entry.test_name}",
            ))
        else:
            seen.add(entry)
            if entry not in absent:
                required_unique.append(entry)
        if entry not in absent and entry not in inventory.tests:
            violations.append(Violation(
                "list.stale", list_name, "-",
                f"listed test is not in the actual nextest inventory: {entry.binary_id} {entry.test_name}",
            ))

    canonical_outcomes: dict[TestId, str] = {}
    unknown_results: list[TestId] = []
    canonical_failed: set[TestId] = set()
    for raw_id, status in results.terminal_events:
        canonical = inventory.canonical_test(raw_id)
        if canonical is None:
            if raw_id not in unknown_results:
                unknown_results.append(raw_id)
            continue
        canonical_outcomes[canonical] = status
        if status == "failed":
            canonical_failed.add(canonical)
        elif status == "passed":
            canonical_failed.discard(canonical)
    for raw_id in unknown_results:
        violations.append(Violation(
            "result.unknown", "results", "-",
            f"result test is not in the actual nextest inventory: {raw_id.binary_id} {raw_id.test_name}",
        ))
    required_set = set(required_unique)
    for test_id in sorted(canonical_failed, key=lambda t: (t.binary_id, t.test_name)):
        if test_id not in required_set:
            violations.append(Violation(
                "result.failed", "results", "-",
                f"test failed in results: {test_id.binary_id} {test_id.test_name}",
            ))
    if results.failed_suites and not canonical_failed:
        violations.append(Violation(
            "result.suite_failed", "results", "-",
            "results report at least one failed test suite without a matching failed test event",
        ))
    passed_required = 0
    for test_id in required_unique:
        status = canonical_outcomes.get(test_id)
        label = f"{test_id.binary_id} {test_id.test_name}"
        if status is None:
            violations.append(Violation(
                "required.missing_result", "results", "-",
                f"required listed test has no result: {label}",
            ))
        elif status == "passed":
            passed_required += 1
        elif status == "failed":
            violations.append(Violation(
                "required.failed", "results", "-",
                f"required listed test failed: {label}",
            ))
        elif status == "ignored":
            violations.append(Violation(
                "required.not_run", "results", "-",
                f"required listed test was ignored/skipped instead of run: {label}",
            ))
        else:
            violations.append(Violation(
                "required.not_passed", "results", "-",
                f"required listed test did not pass ({status}): {label}",
            ))
    violations = _dedupe(violations)
    return {
        "mode": "verify-private",
        "ok": not violations,
        "crates": requested,
        "inventory": {"suites": len(inventory.packages), "tests": len(inventory.tests)},
        "results": {"outcomes": len(results.outcomes), "test_events": results.test_events},
        "list": {
            "path": list_name,
            "entries": len(entries),
            "relevant": len(relevant),
            "other_platform": other_platform,
            "required": len(required_unique),
            "passed": passed_required,
        },
        "violations": [violation.as_dict() for violation in violations],
    }


def _format_diff_report(report: dict[str, Any]) -> str:
    lines = [
        f"evidence-guard: diff sha256 {report['diff_sha256']}",
        f"evidence-guard: {report['file_count']} file(s), {len(report['violations'])} violation(s)",
    ]
    for violation in report["violations"]:
        location = violation["path"] if violation["line"] == "-" else f"{violation['path']}:{violation['line']}"
        lines.append(f"FAIL [{violation['code']}] {location}: {violation['message']}")
    review = report["review"]
    if report["ok"]:
        if review["accepted"]:
            lines.append(
                f"evidence-guard: OK: independent review accepted for exact diff "
                f"(reviewer {review['reviewer']}, author {review['author']})"
            )
        else:
            lines.append("evidence-guard: OK: no evidence-weakening changes")
    else:
        for error in review["errors"]:
            lines.append(f"evidence-guard: REVIEW: {error}")
        lines.append(
            f"evidence-guard: BLOCKED: independent review bound to diff_sha256 {report['diff_sha256']} "
            f"is required; self-approval and arbitrary skips are not accepted"
        )
    return "\n".join(lines)


def _format_private_report(report: dict[str, Any]) -> str:
    lines = [
        f"evidence-guard: private verification for crates: {', '.join(report['crates'])}",
        (
            f"evidence-guard: inventory {report['inventory']['suites']} suite(s), "
            f"{report['inventory']['tests']} test(s); results {report['results']['outcomes']} outcome(s); "
            f"list {report['list']['entries']} entry/entries ({report['list']['relevant']} in requested crates)"
        ),
    ]
    for name in report["list"]["other_platform"]:
        lines.append(f"requires another platform: {name}")
    for violation in report["violations"]:
        location = violation["path"] if violation["line"] == "-" else f"{violation['path']}:{violation['line']}"
        lines.append(f"FAIL [{violation['code']}] {location}: {violation['message']}")
    if report["ok"]:
        lines.append(
            f"evidence-guard: private verification OK: "
            f"{report['list']['passed']}/{report['list']['required']} required listed test(s) passed"
        )
    else:
        lines.append("evidence-guard: private verification BLOCKED: stale or missing required entries are fatal")
    return "\n".join(lines)


def _read_bytes(path: str, stdin_state: dict[str, bool]) -> bytes:
    if path == "-":
        if stdin_state["used"]:
            raise GuardInputError("standard input can be used for only one input")
        stdin_state["used"] = True
        return sys.stdin.buffer.read()
    try:
        return Path(path).read_bytes()
    except OSError as exc:
        raise GuardInputError(f"cannot read {path}: {exc}") from exc


def _read_text(path: str, stdin_state: dict[str, bool], label: str) -> str:
    data = _read_bytes(path, stdin_state)
    try:
        return data.decode("utf-8")
    except UnicodeDecodeError as exc:
        raise GuardInputError(f"{label} is not valid UTF-8: {exc}") from exc


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = parser.add_subparsers(dest="mode", required=True)

    p_diff = sub.add_parser("diff", aliases=["check"], help="check a unified diff")
    p_diff.add_argument("diff_path", nargs="?", default="-", help="unified diff path (default: stdin)")
    p_diff.add_argument("--diff", dest="diff_opt", default=None, help="unified diff path (alternative to positional)")
    p_diff.add_argument("--author", default=None, help="author identity for independent-review checks")
    p_diff.add_argument("--review", default=None, help="review attestation JSON bound to the exact diff")
    p_diff.add_argument("--json", action="store_true", help="print a JSON report")

    p_private = sub.add_parser("verify-private", aliases=["private"], help="reconcile nextest inventory/results with the reference-data list")
    p_private.add_argument("--inventory", required=True, help="cargo nextest list --message-format json output")
    p_private.add_argument("--results", required=True, help="cargo nextest run --message-format libtest-json-plus output")
    p_private.add_argument("--list", dest="list_path", default=str(DEFAULT_NEEDS_LIST), help="needs-reference-data.txt path")
    p_private.add_argument("--workspace", action="store_true")
    p_private.add_argument("--crate", action="append", default=[], dest="crate_single", help="requested crate (repeatable)")
    p_private.add_argument("--crates", action="append", default=[], dest="crate_list", help="comma-separated requested crates")
    p_private.add_argument("--json", action="store_true", help="print a JSON report")

    args = parser.parse_args(argv)
    stdin_state = {"used": False}
    try:
        if args.mode in {"diff", "check"}:
            if args.diff_opt is not None:
                if args.diff_path != "-":
                    parser.error("give the diff either positionally or with --diff, not both")
                diff_path = args.diff_opt
            else:
                diff_path = args.diff_path
            diff_bytes = _read_bytes(diff_path, stdin_state)
            review = None
            if args.review is not None:
                review_text = _read_text(args.review, stdin_state, "review")
                try:
                    review = json.loads(review_text)
                except json.JSONDecodeError as exc:
                    raise GuardInputError(f"review is not valid JSON: {exc.msg} at line {exc.lineno}") from exc
            report = evaluate_diff(diff_bytes, author=args.author, review=review)
            print(json.dumps(report, indent=2, sort_keys=True) if args.json else _format_diff_report(report))
            return 0 if report["ok"] else 1
        crates = list(args.crate_single)
        for chunk in args.crate_list:
            crates.extend(part for part in re.split(r"[,\s]+", chunk) if part)
        inventory_text = _read_text(args.inventory, stdin_state, "inventory")
        if args.workspace:
            if crates:
                raise GuardInputError("--workspace and --crate are mutually exclusive")
            crates = sorted(set(parse_inventory_json(inventory_text).packages.values()))
        results_text = _read_text(args.results, stdin_state, "results")
        list_text = _read_text(args.list_path, stdin_state, "reference list")
        if args.workspace:
            crates = sorted(set(crates) | {t.binary_id.split("::")[0] for t in parse_needs_reference_list(list_text)})
        report = verify_private(
            inventory_text, results_text, list_text, crates,
            list_name=args.list_path,
        )
        print(json.dumps(report, indent=2, sort_keys=True) if args.json else _format_private_report(report))
        return 0 if report["ok"] else 1
    except GuardInputError as exc:
        print(f"evidence-guard: error: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
