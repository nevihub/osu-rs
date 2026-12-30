#!/usr/bin/env python3
"""Cross-machine manifest, isolated run and report integration tool.

Usage:
  python3 -I tools/verify/verify.py manifest --root . --source crates --fixture reference/golden --output snapshot.json
  python3 -I tools/verify/verify.py preflight --root . --manifest snapshot.json [--json]
  python3 -I tools/verify/verify.py diff --old base.json --new snapshot.json
  python3 -I tools/verify/verify.py run --root . --plan verify-plan.json --state-dir ../verify-state --report report.json
  python3 -I tools/verify/verify.py integrate --root . --plan verify-plan.json --reports report.json [--json]
"""

import argparse
import fnmatch
import hashlib
import json
import math
import os
import platform
import re
import subprocess
import sys
import tempfile
import time
from datetime import datetime, timezone
from pathlib import Path

SCHEMA = 1
MANIFEST_KIND = "verify-manifest"
REPORT_KIND = "verify-report"
DEFAULT_EXCLUDES = (".git", "target", "__pycache__", ".pytest_cache", ".verify-state")
HEX64 = re.compile(r"^[0-9a-f]{64}$")
SAFE_ID = re.compile(r"^[A-Za-z0-9_.-]+$")
DRIVE = re.compile(r"^[A-Za-z]:")


class InputError(Exception):
    pass


class ParseError(Exception):
    pass


def sha256_hex(data):
    return hashlib.sha256(data).hexdigest()


def canonical_json(obj):
    return json.dumps(obj, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode("utf-8")


def is_number(value):
    return isinstance(value, (int, float)) and not isinstance(value, bool) and math.isfinite(float(value))


def is_int(value):
    return isinstance(value, int) and not isinstance(value, bool)


def validate_relpath(path, *, allow_dot=False):
    if not isinstance(path, str) or not path:
        raise InputError(f"path must be a non-empty relative string: {path!r}")
    if allow_dot and path == ".":
        return "."
    if "\x00" in path or "\\" in path or any(ord(ch) < 32 or ord(ch) == 127 for ch in path):
        raise InputError(f"unsafe path characters: {path!r}")
    if path.startswith("/") or DRIVE.match(path):
        raise InputError(f"path must be relative: {path!r}")
    parts = path.split("/")
    if any(part in ("", ".", "..") for part in parts):
        raise InputError(f"unsafe relative path: {path!r}")
    return path


def validate_root(root):
    return validate_relpath(root, allow_dot=True)


def cli_root(value):
    return validate_root(Path(value).as_posix())


def validate_pattern(pattern):
    if not isinstance(pattern, str) or not pattern:
        raise InputError(f"exclude pattern must be non-empty: {pattern!r}")
    if "\x00" in pattern or "\\" in pattern or any(ord(ch) < 32 or ord(ch) == 127 for ch in pattern):
        raise InputError(f"unsafe exclude pattern: {pattern!r}")
    if pattern.startswith("/") or DRIVE.match(pattern):
        raise InputError(f"exclude pattern must be relative: {pattern!r}")
    parts = pattern.split("/")
    if any(part in ("", ".", "..") for part in parts):
        raise InputError(f"unsafe exclude pattern: {pattern!r}")
    return pattern


def is_excluded(rel, patterns):
    parts = rel.split("/")
    for pattern in patterns:
        if "/" in pattern:
            if fnmatch.fnmatchcase(rel, pattern) or rel.startswith(pattern + "/"):
                return True
        elif any(fnmatch.fnmatchcase(part, pattern) for part in parts):
            return True
    return False


def entry_for_bytes(data, mode):
    if mode == "fixture":
        return {"sha256": sha256_hex(data), "size": len(data), "kind": "fixture"}
    if b"\x00" not in data:
        try:
            data.decode("utf-8")
        except UnicodeDecodeError:
            pass
        else:
            normalized = data.replace(b"\r\n", b"\n").replace(b"\r", b"\n")
            return {"sha256": sha256_hex(normalized), "size": len(normalized), "kind": "text"}
    return {"sha256": sha256_hex(data), "size": len(data), "kind": "binary"}


def _check_no_symlink(root, relroot):
    cur = root
    parts = [] if relroot == "." else relroot.split("/")
    for part in parts:
        cur = cur / part
        if cur.is_symlink():
            raise InputError(f"symlink not allowed: {cur.relative_to(root).as_posix()}")


def _scan_group(root, roots, excludes, mode):
    entries = []
    seen = set()
    for raw_root in roots:
        relroot = validate_root(raw_root)
        _check_no_symlink(root, relroot)
        target = root if relroot == "." else root / relroot
        try:
            resolved = target.resolve(strict=True)
        except FileNotFoundError:
            raise InputError(f"manifest root not found: {relroot}")
        if not resolved.is_relative_to(root):
            raise InputError(f"manifest root escapes workspace: {relroot}")

        def add_file(rel):
            validate_relpath(rel)
            if rel in seen:
                raise InputError(f"duplicate manifest path: {rel}")
            if is_excluded(rel, excludes):
                return
            path = root / rel
            if not path.is_file():
                raise InputError(f"not a regular file: {rel}")
            data = path.read_bytes()
            seen.add(rel)
            entries.append({"path": rel, **entry_for_bytes(data, mode)})

        if target.is_file():
            add_file(relroot)
        elif target.is_dir():
            for dirpath, dirnames, filenames in os.walk(target, followlinks=False):
                base = Path(dirpath)
                keep = []
                for name in sorted(dirnames):
                    child = base / name
                    rel = child.relative_to(root).as_posix()
                    if is_excluded(rel, excludes):
                        continue
                    if child.is_symlink():
                        raise InputError(f"symlink not allowed: {rel}")
                    keep.append(name)
                dirnames[:] = keep
                for name in sorted(filenames):
                    path = base / name
                    rel = path.relative_to(root).as_posix()
                    if path.is_symlink():
                        raise InputError(f"symlink not allowed: {rel}")
                    if not path.is_file():
                        raise InputError(f"not a regular file: {rel}")
                    add_file(rel)
        else:
            raise InputError(f"manifest root is not a file or directory: {relroot}")
    entries.sort(key=lambda item: item["path"])
    return entries


def scan_manifest(root, source_roots, fixture_roots, excludes):
    root_path = Path(root).resolve()
    if not root_path.is_dir():
        raise InputError(f"workspace root is not a directory: {root}")
    sources = sorted(set(validate_root(cli_root(r)) for r in source_roots))
    fixtures = sorted(set(validate_root(cli_root(r)) for r in fixture_roots))
    if not sources and not fixtures:
        raise InputError("at least one source or fixture root is required")
    overlap = set(sources) & set(fixtures)
    if overlap:
        raise InputError(f"root declared as both source and fixture: {', '.join(sorted(overlap))}")
    patterns = sorted(set(validate_pattern(p) for p in excludes))
    source_entries = _scan_group(root_path, sources, patterns, "source")
    fixture_entries = _scan_group(root_path, fixtures, patterns, "fixture")
    fixture_paths = {entry["path"] for entry in fixture_entries}
    both = sorted(set(entry["path"] for entry in source_entries) & fixture_paths)
    if both:
        raise InputError(f"path declared as both source and fixture: {', '.join(both)}")
    scope = {"source_roots": sources, "fixture_roots": fixtures, "exclude": patterns}
    body = {"schema": SCHEMA, "kind": MANIFEST_KIND, "scope": scope,
            "source": source_entries, "fixtures": fixture_entries}
    return {**body, "snapshot": sha256_hex(canonical_json(body))}


def _under_roots(path, roots):
    return any(root == "." or path == root or path.startswith(root + "/") for root in roots)


def validate_manifest(data):
    if not isinstance(data, dict):
        raise InputError("manifest must be a JSON object")
    keys = {"schema", "kind", "scope", "source", "fixtures", "snapshot"}
    if set(data) != keys:
        raise InputError(f"manifest fields must be {sorted(keys)}, got {sorted(data)}")
    if not is_int(data["schema"]) or data["schema"] != SCHEMA:
        raise InputError(f"unsupported manifest schema: {data['schema']!r}")
    if data["kind"] != MANIFEST_KIND:
        raise InputError(f"unexpected manifest kind: {data['kind']!r}")
    snapshot = data["snapshot"]
    if not isinstance(snapshot, str) or not HEX64.match(snapshot):
        raise InputError("manifest snapshot must be a lowercase sha256")
    body = {key: data[key] for key in ("schema", "kind", "scope", "source", "fixtures")}
    if sha256_hex(canonical_json(body)) != snapshot:
        raise InputError("manifest snapshot digest mismatch")

    scope = data["scope"]
    if not isinstance(scope, dict) or set(scope) != {"source_roots", "fixture_roots", "exclude"}:
        raise InputError("manifest scope is malformed")
    for key in ("source_roots", "fixture_roots"):
        roots = scope[key]
        if not isinstance(roots, list):
            raise InputError(f"manifest {key} must be a list")
        validated = [validate_root(root) for root in roots]
        if validated != sorted(set(validated)):
            raise InputError(f"manifest {key} must be sorted and unique")
    if set(scope["source_roots"]) & set(scope["fixture_roots"]):
        raise InputError("manifest root declared for both source and fixture")
    if not scope["source_roots"] and not scope["fixture_roots"]:
        raise InputError("manifest has no roots")
    excludes = scope["exclude"]
    if not isinstance(excludes, list):
        raise InputError("manifest exclude must be a list")
    validated_excludes = [validate_pattern(item) for item in excludes]
    if validated_excludes != sorted(set(validated_excludes)):
        raise InputError("manifest exclude must be sorted and unique")

    seen = set()
    for key, mode in (("source", "source"), ("fixtures", "fixture")):
        entries = data[key]
        if not isinstance(entries, list):
            raise InputError(f"manifest {key} must be a list")
        last_path = None
        for entry in entries:
            if not isinstance(entry, dict) or set(entry) != {"path", "sha256", "size", "kind"}:
                raise InputError(f"malformed manifest entry in {key}")
            path = validate_relpath(entry["path"])
            if last_path is not None and path <= last_path:
                raise InputError(f"manifest {key} paths must be sorted and unique")
            last_path = path
            if path in seen:
                raise InputError(f"duplicate manifest path: {path}")
            seen.add(path)
            if not isinstance(entry["sha256"], str) or not HEX64.match(entry["sha256"]):
                raise InputError(f"invalid sha256 for {path}")
            if not is_int(entry["size"]) or entry["size"] < 0:
                raise InputError(f"invalid size for {path}")
            allowed_kinds = ("text", "binary") if mode == "source" else ("fixture",)
            if entry["kind"] not in allowed_kinds:
                raise InputError(f"invalid kind for {path}: {entry['kind']!r}")
            if not _under_roots(path, scope["source_roots" if key == "source" else "fixture_roots"]):
                raise InputError(f"{path} is outside its declared roots")
    return data


def load_manifest(path):
    try:
        data = json.loads(Path(path).read_text(encoding="utf-8"))
    except OSError as exc:
        raise InputError(f"cannot read manifest {path}: {exc}")
    except json.JSONDecodeError as exc:
        raise InputError(f"manifest {path} is not valid JSON: {exc}")
    return validate_manifest(data)


def _entry_map(manifest):
    mapping = {}
    for key, category in (("source", "source"), ("fixtures", "fixture")):
        for entry in manifest[key]:
            mapping[entry["path"]] = (category, {k: v for k, v in entry.items() if k != "path"})
    return mapping


def compare_manifests(expected, actual):
    exp = _entry_map(expected)
    act = _entry_map(actual)
    changed, missing, unlisted = [], [], []
    for path in sorted(set(exp) | set(act)):
        if path not in act:
            missing.append({"path": path, "category": exp[path][0]})
        elif path not in exp:
            unlisted.append({"path": path, "category": act[path][0]})
        elif exp[path] != act[path]:
            changed.append({"path": path, "category": exp[path][0]})
    return {"ok": not (changed or missing or unlisted), "snapshot": expected["snapshot"],
            "actual_snapshot": actual["snapshot"], "changed": changed, "missing": missing, "unlisted": unlisted}


def preflight(expected, root):
    scope = expected["scope"]
    actual = scan_manifest(root, scope["source_roots"], scope["fixture_roots"], scope["exclude"])
    return compare_manifests(expected, actual)


def diff_manifests(old, new):
    old_map = _entry_map(old)
    new_map = _entry_map(new)
    details = []
    for path in sorted(set(old_map) | set(new_map)):
        if path not in old_map:
            details.append({"path": path, "status": "added", "category": new_map[path][0]})
        elif path not in new_map:
            details.append({"path": path, "status": "removed", "category": old_map[path][0]})
        elif old_map[path] != new_map[path]:
            details.append({"path": path, "status": "modified", "category": new_map[path][0]})
    return details


def changed_paths(old, new):
    if old is None:
        return []
    return [item["path"] for item in diff_manifests(old, new)]


def format_preflight(result):
    pieces = []
    for name in ("changed", "missing", "unlisted"):
        items = result[name]
        if items:
            pieces.append(f"{name}: " + ", ".join(f"{item['path']} ({item['category']})" for item in items))
    return "; ".join(pieces) if pieces else "matches expected snapshot"


def _tool_version(cmd):
    try:
        result = subprocess.run(cmd, capture_output=True, text=True, timeout=10)
    except (OSError, subprocess.SubprocessError):
        return None
    if result.returncode != 0:
        return None
    lines = result.stdout.strip().splitlines()
    return lines[0].strip() if lines else None


def machine_info(override=None):
    host = platform.node() or "unknown"
    if override is not None:
        if not isinstance(override, str) or not override.strip() or any(ord(c) < 32 for c in override):
            raise InputError(f"invalid machine id: {override!r}")
        ident = override
    else:
        ident = f"{host}-{platform.system().lower()}-{platform.machine().lower()}"
    return {"id": ident, "hostname": host, "system": platform.system(),
            "release": platform.release(), "machine": platform.machine(),
            "python": platform.python_version()}


def toolchain_info(override=None):
    python_version = platform.python_version()
    if override is not None:
        if not isinstance(override, str) or not override.strip() or any(ord(c) < 32 for c in override):
            raise InputError(f"invalid toolchain id: {override!r}")
        return {"id": override, "python": python_version, "rustc": None, "cargo": None}
    rustc = _tool_version(["rustc", "--version"])
    cargo = _tool_version(["cargo", "--version"])
    ident = f"rustc={rustc or 'none'}|cargo={cargo or 'none'}|python={python_version}|impl={sys.implementation.name}"
    return {"id": ident, "python": python_version, "rustc": rustc, "cargo": cargo}


def run_key(machine_id, toolchain_id, snapshot):
    payload = {"machine": machine_id, "toolchain": toolchain_id, "snapshot": snapshot}
    return sha256_hex(canonical_json(payload))[:32]


def _resolve_plan_path(plan_path, value):
    path = Path(value)
    if path.is_absolute():
        return path
    return Path(plan_path).resolve().parent / path


def load_plan(plan_path):
    try:
        raw = json.loads(Path(plan_path).read_text(encoding="utf-8"))
    except OSError as exc:
        raise InputError(f"cannot read plan {plan_path}: {exc}")
    except json.JSONDecodeError as exc:
        raise InputError(f"plan {plan_path} is not valid JSON: {exc}")
    if not isinstance(raw, dict):
        raise InputError("plan must be a JSON object")
    allowed = {"schema", "kind", "snapshot", "base_snapshot", "commands", "review"}
    unknown = set(raw) - allowed
    if unknown:
        raise InputError(f"unknown plan fields: {', '.join(sorted(unknown))}")
    if not is_int(raw.get("schema")) or raw["schema"] != SCHEMA:
        raise InputError(f"unsupported plan schema: {raw.get('schema')!r}")
    if "kind" in raw and raw["kind"] != "verify-plan":
        raise InputError(f"unexpected plan kind: {raw['kind']!r}")
    snapshot = raw.get("snapshot")
    if not isinstance(snapshot, str) or not snapshot:
        raise InputError("plan snapshot is required")
    base_snapshot = raw.get("base_snapshot")
    if base_snapshot is not None and (not isinstance(base_snapshot, str) or not base_snapshot):
        raise InputError("plan base_snapshot must be a non-empty string")

    raw_commands = raw.get("commands")
    if not isinstance(raw_commands, list) or not raw_commands:
        raise InputError("plan commands must be a non-empty list")
    commands = []
    seen_ids = set()
    command_keys = {"id", "kind", "argv", "timeout", "parser", "metrics"}
    for item in raw_commands:
        if not isinstance(item, dict):
            raise InputError("plan command must be an object")
        extra = set(item) - command_keys
        if extra:
            raise InputError(f"unknown command fields: {', '.join(sorted(extra))}")
        cid = item.get("id")
        if not isinstance(cid, str) or not SAFE_ID.match(cid):
            raise InputError(f"invalid command id: {cid!r}")
        if cid in seen_ids:
            raise InputError(f"duplicate command id: {cid}")
        seen_ids.add(cid)
        kind = item.get("kind", "command")
        if kind not in ("command", "test", "performance"):
            raise InputError(f"{cid}: unknown kind {kind!r}")
        argv = item.get("argv")
        if not isinstance(argv, list) or not argv or not all(isinstance(arg, str) for arg in argv):
            raise InputError(f"{cid}: argv must be a non-empty list of strings")
        if any("\x00" in arg for arg in argv) or not argv[0]:
            raise InputError(f"{cid}: argv contains an invalid argument")
        timeout = item.get("timeout", 1800)
        if not is_number(timeout) or timeout <= 0:
            raise InputError(f"{cid}: timeout must be a positive number")
        if "parser" in item and kind != "test":
            raise InputError(f"{cid}: parser is only valid for test commands")
        parser_name = item.get("parser", "auto") if kind == "test" else None
        if kind == "test" and parser_name not in ("auto", "nextest", "cargo-test", "pytest", "unittest"):
            raise InputError(f"{cid}: unknown test parser {parser_name!r}")
        if "metrics" in item and kind != "performance":
            raise InputError(f"{cid}: metrics is only valid for performance commands")
        metrics = []
        if kind == "performance":
            raw_metrics = item.get("metrics")
            if not isinstance(raw_metrics, list) or not raw_metrics:
                raise InputError(f"{cid}: performance commands require metrics")
            metric_names = set()
            metric_keys = {"name", "pattern", "budget_min", "budget_max"}
            for metric in raw_metrics:
                if not isinstance(metric, dict):
                    raise InputError(f"{cid}: metric must be an object")
                if set(metric) - metric_keys:
                    raise InputError(f"{cid}: unknown metric fields: {', '.join(sorted(set(metric) - metric_keys))}")
                name = metric.get("name")
                if not isinstance(name, str) or not SAFE_ID.match(name):
                    raise InputError(f"{cid}: invalid metric name {name!r}")
                if name in metric_names:
                    raise InputError(f"{cid}: duplicate metric {name}")
                metric_names.add(name)
                pattern = metric.get("pattern")
                if not isinstance(pattern, str) or not pattern:
                    raise InputError(f"{cid}: metric {name} pattern is required")
                try:
                    compiled = re.compile(pattern, re.MULTILINE)
                except re.error as exc:
                    raise InputError(f"{cid}: metric {name} invalid regex: {exc}")
                if compiled.groups < 1:
                    raise InputError(f"{cid}: metric {name} pattern needs a capture group")
                budget_min = metric.get("budget_min")
                budget_max = metric.get("budget_max")
                if budget_min is not None and not is_number(budget_min):
                    raise InputError(f"{cid}: metric {name} budget_min must be a number")
                if budget_max is not None and not is_number(budget_max):
                    raise InputError(f"{cid}: metric {name} budget_max must be a number")
                if budget_min is not None and budget_max is not None and budget_min > budget_max:
                    raise InputError(f"{cid}: metric {name} budget_min exceeds budget_max")
                metrics.append({"name": name, "pattern": pattern,
                                "budget_min": budget_min, "budget_max": budget_max})
        commands.append({"id": cid, "kind": kind, "argv": argv, "timeout": timeout,
                         "parser": parser_name, "metrics": metrics})

    review_raw = raw.get("review")
    if review_raw is None:
        review = {"required": False}
    else:
        if not isinstance(review_raw, dict) or set(review_raw) - {"required"}:
            raise InputError("plan review must be an object with optional required boolean")
        required = review_raw.get("required", True)
        if not isinstance(required, bool):
            raise InputError("plan review.required must be a boolean")
        review = {"required": required}
    return {"commands": commands, "review": review,
            "snapshot_path": _resolve_plan_path(plan_path, snapshot),
            "base_snapshot_path": _resolve_plan_path(plan_path, base_snapshot) if base_snapshot else None}


def plan_signature(plan, snapshot, base_snapshot):
    body = {"commands": plan["commands"], "review": plan["review"],
            "snapshot": snapshot, "base_snapshot": base_snapshot}
    return sha256_hex(canonical_json(body))


def load_plan_bundle(plan_path):
    plan = load_plan(plan_path)
    expected = load_manifest(plan["snapshot_path"])
    base = load_manifest(plan["base_snapshot_path"]) if plan["base_snapshot_path"] else None
    return plan, expected, base


NEXTEST_SUMMARY = re.compile(r"^[ \t]*Summary \[[^\]]*\]\s+(\d+)\s+tests?\s+run:\s*(.+)$", re.MULTILINE)
NEXTEST_TOKEN = re.compile(r"(\d+)\s+(passed|failed|skipped|ignored)\b")
CARGO_TEST_RESULT = re.compile(
    r"^test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out",
    re.MULTILINE)
PYTEST_LINE = re.compile(r"=+\s*([^=\n]+?)\s+in\s+[0-9.]+s(?:\s+\([^)]*\))?\s*=+")
PYTEST_TOKEN = re.compile(r"(\d+)\s+(passed|failed|skipped|error|errors|xfailed|xpassed|deselected)\b")


def parse_nextest(text):
    counts = {"passed": 0, "failed": 0, "skipped": 0}
    found = False
    for match in NEXTEST_SUMMARY.finditer(text):
        found = True
        total = int(match.group(1))
        local = {"passed": 0, "failed": 0, "skipped": 0}
        for number, label in NEXTEST_TOKEN.findall(match.group(2)):
            key = "skipped" if label in ("skipped", "ignored") else label
            local[key] += int(number)
        if local["passed"] + local["failed"] != total:
            raise ParseError(f"nextest summary does not add up: {total} run vs {local}")
        for key in counts:
            counts[key] += local[key]
    if not found:
        raise ParseError("no nextest summary found")
    return counts


def parse_cargo_test(text):
    matches = list(CARGO_TEST_RESULT.finditer(text))
    if not matches:
        raise ParseError("no cargo test result line found")
    counts = {"passed": 0, "failed": 0, "skipped": 0}
    for match in matches:
        counts["passed"] += int(match.group(1))
        counts["failed"] += int(match.group(2))
        counts["skipped"] += int(match.group(3))
    return counts


def parse_pytest(text):
    matches = list(PYTEST_LINE.finditer(text))
    if not matches:
        raise ParseError("no pytest summary found")
    tokens = PYTEST_TOKEN.findall(matches[-1].group(1))
    if not tokens:
        raise ParseError("pytest summary has no test counts")
    counts = {"passed": 0, "failed": 0, "skipped": 0}
    for number, label in tokens:
        if label in ("failed", "error", "errors"):
            counts["failed"] += int(number)
        elif label in ("skipped", "xfailed"):
            counts["skipped"] += int(number)
        elif label in ("passed", "xpassed"):
            counts["passed"] += int(number)
    return counts


def parse_unittest(text):
    summary = re.search(r"(?m)^Ran (\d+) tests? in [\d.]+s\s+OK(?: \(skipped=(\d+)\))?\s*\Z", text)
    if not summary:
        raise ParseError("missing successful unittest summary")
    skipped = int(summary[2] or 0)
    return {"passed": int(summary[1]) - skipped, "failed": 0, "skipped": skipped}


def parse_tests(parser_name, text):
    parsers = {"nextest": parse_nextest, "cargo-test": parse_cargo_test, "pytest": parse_pytest,
               "unittest": parse_unittest}
    order = [parser_name] if parser_name != "auto" else ["nextest", "cargo-test", "pytest"]
    errors = []
    for name in order:
        try:
            counts = parsers[name](text)
        except ParseError as exc:
            errors.append(f"{name}: {exc}")
            continue
        total = counts["passed"] + counts["failed"] + counts["skipped"]
        return {"passed": counts["passed"], "failed": counts["failed"],
                "skipped": counts["skipped"], "total": total, "parser": name}
    raise ParseError("; ".join(errors))


def parse_performance(metrics_spec, text):
    results = []
    for spec in metrics_spec:
        matches = list(re.compile(spec["pattern"], re.MULTILINE).finditer(text))
        if not matches:
            raise ParseError(f"metric {spec['name']!r} did not match output")
        raw = matches[-1].group(1)
        try:
            value = float(raw)
        except (TypeError, ValueError):
            raise ParseError(f"metric {spec['name']!r} value is not numeric: {raw!r}")
        if not math.isfinite(value):
            raise ParseError(f"metric {spec['name']!r} value is not finite: {raw!r}")
        results.append({"name": spec["name"], "value": value,
                        "budget_min": spec["budget_min"], "budget_max": spec["budget_max"],
                        "ok": metric_is_ok(value, spec["budget_min"], spec["budget_max"])})
    return results


def metric_is_ok(value, minimum, maximum):
    if not is_number(value):
        return False
    if minimum is not None and value < minimum:
        return False
    if maximum is not None and value > maximum:
        return False
    return True


def assess_command(spec, entry, *, check_status):
    problems = []

    def add(category, message):
        problems.append((category, message))

    if not isinstance(entry, dict):
        return {"ok": False, "status": "failed", "tests": None, "metrics": None,
                "problems": [("incomplete", "command report is not an object")]}
    required = ["id", "kind", "argv", "exit_code", "timed_out", "duration_ms",
                "stdout_sha256", "stderr_sha256", "output_sha256"]
    if check_status:
        required.append("status")
    for key in required:
        if key not in entry:
            add("incomplete", f"missing field {key}")
    if entry.get("id") != spec["id"]:
        add("mismatched", f"command id {entry.get('id')!r} does not match {spec['id']!r}")
    if entry.get("kind") != spec["kind"]:
        add("mismatched", f"command kind {entry.get('kind')!r} does not match {spec['kind']!r}")
    if entry.get("argv") != spec["argv"]:
        add("mismatched", "command argv does not match plan")
    timed_out = entry.get("timed_out")
    if not isinstance(timed_out, bool):
        add("incomplete", "timed_out must be a boolean")
        timed_out = True
    exit_code = entry.get("exit_code")
    if exit_code is not None and (not is_int(exit_code)):
        add("incomplete", "exit_code must be an integer or null")
        exit_code = None
    error = entry.get("error")
    if error is not None and not isinstance(error, str):
        add("incomplete", "error must be a string or null")
        error = "invalid error field"
    if timed_out:
        add("failing", "command timed out")
    elif exit_code is not None and exit_code != 0:
        add("failing", f"exit code {exit_code}")
    elif exit_code is None and error is None:
        add("incomplete", "missing exit_code and error")
    if error:
        add("failing", f"command error: {error}")
    parse_error = entry.get("parse_error")
    if parse_error is not None and not isinstance(parse_error, str):
        add("incomplete", "parse_error must be a string or null")
    elif parse_error:
        add("incomplete", f"could not parse output: {parse_error}")
    duration = entry.get("duration_ms")
    if not is_number(duration) or duration < 0:
        add("incomplete", "duration_ms must be a non-negative number")
    for key in ("stdout_sha256", "stderr_sha256", "output_sha256"):
        value = entry.get(key)
        if not isinstance(value, str) or not HEX64.match(value):
            add("incomplete", f"{key} must be a lowercase sha256")

    parsed_tests = None
    if spec["kind"] == "test":
        tests = entry.get("tests")
        if not isinstance(tests, dict):
            add("incomplete", "missing test summary")
        else:
            values = {}
            tests_valid = True
            for key in ("passed", "failed", "skipped", "total"):
                value = tests.get(key)
                if not is_int(value) or value < 0:
                    add("incomplete", f"tests.{key} must be a non-negative integer")
                    tests_valid = False
                else:
                    values[key] = value
            parser_name = tests.get("parser")
            if not isinstance(parser_name, str) or not parser_name:
                add("incomplete", "tests.parser must be a non-empty string")
                tests_valid = False
            if tests_valid:
                if values["total"] != values["passed"] + values["failed"] + values["skipped"]:
                    add("mismatched", "tests total does not equal passed+failed+skipped")
                if values["passed"] < 1:
                    add("failing", "no tests passed")
                if values["failed"] != 0:
                    add("failing", f"{values['failed']} tests failed")
                parsed_tests = {**values, "parser": parser_name}
    elif entry.get("tests") is not None:
        add("mismatched", "tests summary present for non-test command")

    parsed_metrics = None
    if spec["kind"] == "performance":
        performance = entry.get("performance")
        if not isinstance(performance, dict) or not isinstance(performance.get("metrics"), list):
            add("incomplete", "missing performance metrics")
        elif not performance["metrics"]:
            add("incomplete", "performance metrics list is empty")
        else:
            specs = {metric["name"]: metric for metric in spec["metrics"]}
            by_name = {}
            for metric in performance["metrics"]:
                if not isinstance(metric, dict) or not isinstance(metric.get("name"), str):
                    add("incomplete", "malformed performance metric entry")
                    continue
                name = metric["name"]
                if name in by_name:
                    add("mismatched", f"duplicate metric {name}")
                    continue
                by_name[name] = metric
                if name not in specs:
                    add("mismatched", f"unexpected metric {name}")
            derived = []
            metrics_complete = True
            for metric_spec in spec["metrics"]:
                name = metric_spec["name"]
                if name not in by_name:
                    add("incomplete", f"missing metric {name}")
                    metrics_complete = False
                    continue
                metric = by_name[name]
                value = metric.get("value")
                if not is_number(value):
                    add("incomplete", f"metric {name} value must be a finite number")
                    metrics_complete = False
                    continue
                if "budget_min" not in metric or "budget_max" not in metric:
                    add("incomplete", f"metric {name} is missing budget fields")
                    metrics_complete = False
                elif (metric.get("budget_min") != metric_spec["budget_min"]
                      or metric.get("budget_max") != metric_spec["budget_max"]):
                    add("mismatched", f"metric {name} budget does not match plan")
                ok_value = metric_is_ok(value, metric_spec["budget_min"], metric_spec["budget_max"])
                if metric.get("ok") is not ok_value:
                    add("mismatched", f"metric {name} ok flag contradicts value and budget")
                if not ok_value:
                    add("failing", f"metric {name}={value} outside budget")
                derived.append({"name": name, "value": value,
                                "budget_min": metric_spec["budget_min"],
                                "budget_max": metric_spec["budget_max"], "ok": ok_value})
            expected_ok = metrics_complete and all(metric["ok"] for metric in derived)
            if "ok" not in performance:
                add("incomplete", "performance.ok is missing")
            elif not isinstance(performance["ok"], bool):
                add("incomplete", "performance.ok must be a boolean")
            elif metrics_complete and performance["ok"] is not expected_ok:
                add("mismatched", "performance.ok contradicts metrics")
            if metrics_complete:
                parsed_metrics = derived
    elif entry.get("performance") is not None:
        add("mismatched", "performance present for non-performance command")

    derived_status = "passed" if not problems else "failed"
    if check_status and "status" in entry and entry.get("status") != derived_status:
        add("mismatched", f"recorded status {entry.get('status')!r} contradicts derived status {derived_status!r}")
    return {"ok": not problems, "status": derived_status, "tests": parsed_tests,
            "metrics": parsed_metrics, "problems": problems}


def assess_review(plan_review, review, snapshot, changed):
    problems = []

    def add(category, message):
        problems.append((category, message))

    required = plan_review["required"]
    if not isinstance(review, dict):
        return [("incomplete", "missing review outcome")]
    if not required:
        if review.get("required") is not False:
            add("mismatched", "review.required must be false")
        if review.get("status") != "not_required":
            add("mismatched", "review.status must be not_required")
        if review.get("ok") is not True:
            add("mismatched", "review.ok must be true when not required")
        return problems
    for key in ("required", "status", "ok", "reviewer", "verdict",
                "snapshot", "changed_files", "findings"):
        if key not in review:
            add("incomplete", f"review is missing field {key}")
    if review.get("required") is not True:
        add("mismatched", "review.required must be true")
    if "snapshot" in review and review.get("snapshot") != snapshot:
        add("stale", "review snapshot does not match expected snapshot")
    if "changed_files" in review:
        files = review.get("changed_files")
        if not isinstance(files, list) or not all(isinstance(item, str) for item in files):
            add("incomplete", "review.changed_files must be a list of paths")
        else:
            try:
                for item in files:
                    validate_relpath(item)
            except InputError as exc:
                add("mismatched", f"review.changed_files has unsafe path: {exc}")
            if files != changed:
                add("mismatched", "review.changed_files does not match expected changed files")
    status = review.get("status")
    if "status" in review:
        if status == "approved":
            if review.get("ok") is not True:
                add("mismatched", "approved review must have ok=true")
        elif status in ("missing", "invalid"):
            add("incomplete", f"review status is {status}")
        elif status == "stale":
            add("stale", "review is stale")
        elif status == "mismatched":
            add("mismatched", "review is mismatched")
        elif status == "rejected":
            add("failing", "review rejected the change")
        else:
            add("incomplete", f"unknown review status: {status!r}")
    if "ok" in review and not isinstance(review.get("ok"), bool):
        add("incomplete", "review.ok must be a boolean")
    verdict = review.get("verdict")
    if "verdict" in review:
        if verdict == "approved":
            pass
        elif verdict in ("rejected", "changes_requested"):
            add("failing", f"review verdict is {verdict}")
        else:
            add("incomplete", f"invalid review verdict: {verdict!r}")
    if "reviewer" in review and (not isinstance(review.get("reviewer"), str)
                                 or not review["reviewer"].strip()):
        add("incomplete", "review.reviewer must be a non-empty string")
    if "findings" in review:
        findings = review.get("findings")
        if not isinstance(findings, list):
            add("incomplete", "review.findings must be a list")
        elif any(isinstance(item, dict) and item.get("blocking") is True for item in findings):
            add("failing", "review reports blocking findings")
    return problems


def review_is_blocking(findings):
    return any(isinstance(item, dict) and item.get("blocking") is True for item in findings)


def evaluate_review(required, review_path, snapshot, changed):
    if not required:
        return {"required": False, "status": "not_required", "ok": True}
    result = {"required": True, "status": "missing", "ok": False, "reviewer": None,
              "verdict": None, "snapshot": None, "changed_files": [], "findings": [],
              "error": None}
    if not review_path:
        result["error"] = "--review file is required by the plan"
        return result
    try:
        data = json.loads(Path(review_path).read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        result["status"] = "invalid"
        result["error"] = f"cannot read review JSON: {exc}"
        return result

    def invalid(message):
        result["status"] = "invalid"
        result["error"] = message
        return result

    if not isinstance(data, dict):
        return invalid("review must be a JSON object")
    reviewer = data.get("reviewer")
    if not isinstance(reviewer, str) or not reviewer.strip():
        return invalid("reviewer must be a non-empty string")
    verdict = data.get("verdict")
    if verdict not in ("approved", "rejected", "changes_requested"):
        return invalid("verdict must be approved, rejected or changes_requested")
    findings = data.get("findings", [])
    if not isinstance(findings, list):
        return invalid("findings must be a list")
    review_snapshot = data.get("snapshot")
    if not isinstance(review_snapshot, str):
        return invalid("snapshot must be a string")
    changed_files = data.get("changed_files")
    if not isinstance(changed_files, list) or not all(isinstance(item, str) for item in changed_files):
        return invalid("changed_files must be a list of paths")
    try:
        for item in changed_files:
            validate_relpath(item)
    except InputError as exc:
        return invalid(f"changed_files has unsafe path: {exc}")

    result.update({"reviewer": reviewer, "verdict": verdict, "snapshot": review_snapshot,
                   "changed_files": sorted(changed_files), "findings": findings})
    if review_snapshot != snapshot:
        result["status"] = "stale"
        result["error"] = "review snapshot does not match expected snapshot"
        return result
    if sorted(changed_files) != changed or len(changed_files) != len(set(changed_files)):
        result["status"] = "mismatched"
        result["error"] = "review changed_files does not match expected changed files"
        result["changed_files"] = changed_files
        return result
    if verdict != "approved":
        result["status"] = "rejected"
        result["error"] = f"review verdict is {verdict}"
        return result
    if review_is_blocking(findings):
        result["status"] = "rejected"
        result["error"] = "review reports blocking findings"
        return result
    result["status"] = "approved"
    result["ok"] = True
    return result


def write_json(obj, path):
    text = json.dumps(obj, indent=2, sort_keys=True, ensure_ascii=False) + "\n"
    if path in (None, "-"):
        sys.stdout.write(text)
        return
    target = Path(path)
    parent = target.parent if str(target.parent) else Path(".")
    parent.mkdir(parents=True, exist_ok=True)
    fd, temp_name = tempfile.mkstemp(prefix=target.name + ".", dir=str(parent))
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as handle:
            handle.write(text)
        os.replace(temp_name, target)
    except BaseException:
        try:
            os.unlink(temp_name)
        except OSError:
            pass
        raise


def execute_command(spec, root, env, *, feedback=False):
    started = time.monotonic()
    stdout = b""
    stderr = b""
    exit_code = None
    timed_out = False
    error = None
    try:
        completed = subprocess.run(spec["argv"], cwd=root, env=env, capture_output=True,
                                   timeout=spec["timeout"])
        exit_code = completed.returncode
        stdout = completed.stdout
        stderr = completed.stderr
    except subprocess.TimeoutExpired as exc:
        timed_out = True
        error = f"timed out after {spec['timeout']}s"
        stdout = exc.stdout or b""
        stderr = exc.stderr or b""
    except OSError as exc:
        error = f"{type(exc).__name__}: {exc}"
    duration_ms = round((time.monotonic() - started) * 1000.0, 3)
    output = (stdout + b"\n" + stderr).decode("utf-8", errors="replace")
    entry = {"id": spec["id"], "kind": spec["kind"], "argv": spec["argv"],
             "exit_code": exit_code, "timed_out": timed_out, "duration_ms": duration_ms,
             "stdout_sha256": sha256_hex(stdout), "stderr_sha256": sha256_hex(stderr),
             "output_sha256": sha256_hex(stdout + b"\n" + stderr),
             "tests": None, "performance": None, "error": error, "parse_error": None}
    if spec["kind"] == "test" and not timed_out and error is None:
        try:
            entry["tests"] = parse_tests(spec["parser"], output)
        except ParseError as exc:
            entry["parse_error"] = str(exc)
    elif spec["kind"] == "test":
        entry["parse_error"] = "test command did not complete"
    if spec["kind"] == "performance" and not timed_out and error is None:
        try:
            metrics = parse_performance(spec["metrics"], output)
            entry["performance"] = {"ok": all(metric["ok"] for metric in metrics), "metrics": metrics}
        except ParseError as exc:
            entry["parse_error"] = str(exc)
    elif spec["kind"] == "performance":
        entry["parse_error"] = "performance command did not complete"
    outcome = assess_command(spec, entry, check_status=False)
    if feedback:
        print(f"{spec['id']}: {outcome['status']} ({duration_ms:.0f} ms)", file=sys.stderr)
        if not outcome["ok"] and output.strip():
            print(output.strip()[-3000:], file=sys.stderr)
    entry["status"] = outcome["status"]
    entry["tests"] = entry["tests"] if spec["kind"] == "test" else None
    entry["performance"] = entry["performance"] if spec["kind"] == "performance" else None
    return entry, outcome


def run_verification(root, plan_path, state_dir, report_path, review_path,
                     machine_id=None, toolchain_id=None, *, feedback=False):
    plan_data, expected, base = load_plan_bundle(plan_path)
    check = preflight(expected, root)
    if not check["ok"]:
        print(f"preflight failed: {format_preflight(check)}", file=sys.stderr)
        return 1
    snapshot = expected["snapshot"]
    base_snapshot = base["snapshot"] if base else None
    changed = changed_paths(base, expected)
    machine = machine_info(machine_id)
    toolchain = toolchain_info(toolchain_id)
    key = run_key(machine["id"], toolchain["id"], snapshot)
    state = Path(state_dir).resolve()
    target_dir = state / "target" / key
    cache_dir = state / "cache" / key
    pycache_dir = cache_dir / "pycache"
    for directory in (target_dir, cache_dir, pycache_dir):
        directory.mkdir(parents=True, exist_ok=True)
    env = dict(os.environ)
    for var in ("OSU_RS_ALLOW_SKIP", "OSU_DIFF_MAPS", "OSU_DIFF_REQUIRE_INPUT", "OSU_DIFF_LIVE",
                "OSU_JUDGE_DIR", "OSU_JUDGE_FILTER", "OSU_UI_FUZZ_SEEDS", "OSU_UI_FUZZ_FIRST"):
        env.pop(var, None)
    env.update({"CARGO_TARGET_DIR": str(target_dir),
                "VERIFY_TARGET_DIR": str(target_dir),
                "VERIFY_CACHE_DIR": str(cache_dir),
                "XDG_CACHE_HOME": str(cache_dir),
                "PYTHONPYCACHEPREFIX": str(pycache_dir)})

    started_at = datetime.now(timezone.utc).isoformat()
    started = time.monotonic()
    commands = []
    failures = []
    total_tests = {"passed": 0, "failed": 0, "skipped": 0}
    total_performance = []
    for spec in plan_data["commands"]:
        entry, outcome = execute_command(spec, Path(root).resolve(), env, feedback=feedback)
        commands.append(entry)
        for category, message in outcome["problems"]:
            failures.append(f"{spec['id']} [{category}]: {message}")
        if outcome["tests"] is not None:
            for key_name in total_tests:
                total_tests[key_name] += outcome["tests"][key_name]
        if outcome["metrics"] is not None:
            for metric in outcome["metrics"]:
                total_performance.append({"command": spec["id"], **metric})
        check = preflight(expected, root)
        if not check["ok"]:
            failures.append(f"{spec['id']}: snapshot drift after command: {format_preflight(check)}")
            break
    review = evaluate_review(plan_data["review"]["required"], review_path, snapshot, changed)
    if not review["ok"]:
        failures.append(f"review: {review.get('error') or review.get('status')}")
    report = {
        "schema": SCHEMA,
        "kind": REPORT_KIND,
        "snapshot": snapshot,
        "base_snapshot": base_snapshot,
        "plan_sha256": plan_signature(plan_data, snapshot, base_snapshot),
        "changed_files": changed,
        "machine": machine,
        "toolchain": toolchain,
        "run_key": key,
        "target_dir": str(target_dir),
        "cache_dir": str(cache_dir),
        "started_at": started_at,
        "duration_ms": round((time.monotonic() - started) * 1000.0, 3),
        "commands": commands,
        "tests": total_tests,
        "performance": total_performance,
        "review": review,
        "failures": failures,
        "ok": not failures,
    }
    write_json(report, report_path)
    for failure in failures:
        print(failure, file=sys.stderr)
    return 0 if not failures else 1


def validate_report_common(report, snapshot, base_snapshot, signature, expected_changed):
    problems = []

    def add(category, message):
        problems.append((category, message))

    if not isinstance(report, dict):
        return [("incomplete", "report must be a JSON object")]
    required = ["schema", "kind", "snapshot", "base_snapshot", "plan_sha256", "changed_files",
                "machine", "toolchain", "run_key", "target_dir", "cache_dir", "started_at",
                "duration_ms", "commands", "tests", "performance", "review", "ok"]
    for key in required:
        if key not in report:
            add("incomplete", f"missing field {key}")
    if "schema" in report and (not is_int(report.get("schema")) or report.get("schema") != SCHEMA):
        add("incomplete", f"unsupported report schema: {report.get('schema')!r}")
    if "kind" in report and report.get("kind") != REPORT_KIND:
        add("incomplete", f"unexpected report kind: {report.get('kind')!r}")
    if "started_at" in report and not isinstance(report.get("started_at"), str):
        add("incomplete", "started_at must be a string")
    if "duration_ms" in report and (not is_number(report.get("duration_ms")) or report["duration_ms"] < 0):
        add("incomplete", "duration_ms must be a non-negative number")
    if "snapshot" in report and report.get("snapshot") != snapshot:
        add("stale", "report snapshot does not match expected snapshot")
    if "base_snapshot" in report and report.get("base_snapshot") != base_snapshot:
        add("stale", "report base_snapshot does not match plan")
    if "plan_sha256" in report and report.get("plan_sha256") != signature:
        add("stale", "report plan digest does not match current plan")
    if "changed_files" in report:
        reported = report.get("changed_files")
        if not isinstance(reported, list) or not all(isinstance(item, str) for item in reported):
            add("incomplete", "changed_files must be a list of paths")
        else:
            unsafe = False
            for item in reported:
                try:
                    validate_relpath(item)
                except InputError as exc:
                    add("mismatched", f"changed_files has unsafe path: {exc}")
                    unsafe = True
                    break
            if not unsafe and reported != expected_changed:
                add("mismatched", "changed_files does not match expected changes")

    machine = report.get("machine")
    toolchain = report.get("toolchain")
    machine_id = toolchain_id = None
    if "machine" in report:
        if not isinstance(machine, dict):
            add("incomplete", "machine must be an object")
        else:
            for key in ("id", "hostname", "system", "release", "machine", "python"):
                if not isinstance(machine.get(key), str) or not machine.get(key):
                    add("incomplete", f"machine.{key} must be a non-empty string")
            if isinstance(machine.get("id"), str) and machine["id"]:
                machine_id = machine["id"]
    if "toolchain" in report:
        if not isinstance(toolchain, dict):
            add("incomplete", "toolchain must be an object")
        else:
            if not isinstance(toolchain.get("id"), str) or not toolchain["id"]:
                add("incomplete", "toolchain.id must be a non-empty string")
            else:
                toolchain_id = toolchain["id"]
            if not isinstance(toolchain.get("python"), str) or not toolchain["python"]:
                add("incomplete", "toolchain.python must be a string")
            for key in ("rustc", "cargo"):
                if key not in toolchain:
                    add("incomplete", f"toolchain.{key} is missing")
                elif toolchain[key] is not None and not isinstance(toolchain[key], str):
                    add("incomplete", f"toolchain.{key} must be a string or null")
    if machine_id and toolchain_id:
        expected_key = run_key(machine_id, toolchain_id, snapshot)
        if "run_key" in report and report.get("run_key") != expected_key:
            add("mismatched", "run_key does not match machine, toolchain and snapshot")
        key_hex = report.get("run_key")
        if isinstance(key_hex, str):
            for field in ("target_dir", "cache_dir"):
                value = report.get(field)
                if not isinstance(value, str) or not value:
                    add("incomplete", f"{field} must be a non-empty string")
                elif key_hex not in re.split(r"[\\/]", value):
                    add("mismatched", f"{field} is not keyed by run_key")
            if isinstance(report.get("target_dir"), str) and report["target_dir"] == report.get("cache_dir"):
                add("mismatched", "target_dir and cache_dir must be distinct")
    return problems


def validate_report(plan_data, report, snapshot, base_snapshot, signature, expected_changed):
    problems = validate_report_common(report, snapshot, base_snapshot, signature, expected_changed)
    if not isinstance(report, dict):
        return problems
    planned = {command["id"]: command for command in plan_data["commands"]}
    seen = set()
    aggregate_tests = {"passed": 0, "failed": 0, "skipped": 0}
    derived_performance = []
    raw_commands = report.get("commands")
    if "commands" in report and not isinstance(raw_commands, list):
        problems.append(("incomplete", "commands must be a list"))
    elif isinstance(raw_commands, list):
        for entry in raw_commands:
            if not isinstance(entry, dict) or not isinstance(entry.get("id"), str):
                problems.append(("incomplete", "command entry is not an object with an id"))
                continue
            cid = entry["id"]
            if cid in seen:
                problems.append(("mismatched", f"duplicate command outcome: {cid}"))
                continue
            seen.add(cid)
            if cid not in planned:
                problems.append(("mismatched", f"unexpected command outcome: {cid}"))
                continue
            spec = planned[cid]
            outcome = assess_command(spec, entry, check_status=True)
            for category, message in outcome["problems"]:
                problems.append((category, f"command {cid}: {message}"))
            if outcome["tests"] is not None:
                for key in aggregate_tests:
                    aggregate_tests[key] += outcome["tests"][key]
            if outcome["metrics"] is not None:
                for metric in outcome["metrics"]:
                    derived_performance.append({"command": cid, **metric})
        missing = [cid for cid in planned if cid not in seen]
        if missing:
            problems.append(("incomplete", f"missing command outcomes: {', '.join(missing)}"))
    if "tests" in report:
        reported_tests = report.get("tests")
        if not isinstance(reported_tests, dict):
            problems.append(("incomplete", "tests must be an object"))
        else:
            expected_tests = {**aggregate_tests}
            if any(reported_tests.get(key) != expected_tests[key] for key in aggregate_tests):
                problems.append(("mismatched", "top-level tests do not match command test outcomes"))
            extra = set(reported_tests) - set(expected_tests)
            if extra:
                problems.append(("mismatched", f"unexpected top-level test fields: {', '.join(sorted(extra))}"))
    if "performance" in report:
        reported_perf = report.get("performance")
        if not isinstance(reported_perf, list):
            problems.append(("incomplete", "performance must be a list"))
        elif reported_perf != derived_performance:
            problems.append(("mismatched", "top-level performance does not match command metrics"))
    if "review" in report:
        for category, message in assess_review(plan_data["review"], report.get("review"),
                                               snapshot, expected_changed):
            problems.append((category, message))
    if "ok" in report:
        if report.get("failures") != []:
            problems.append(("failing", "report has failures or lacks a failure list"))
        if not isinstance(report.get("ok"), bool):
            problems.append(("incomplete", "ok must be a boolean"))
        elif report.get("ok") is not True:
            problems.append(("failing", "report is marked failed"))
    return problems


def integrate_reports(root, plan_path, report_paths):
    plan_data, expected, base = load_plan_bundle(plan_path)
    snapshot = expected["snapshot"]
    base_snapshot = base["snapshot"] if base else None
    signature = plan_signature(plan_data, snapshot, base_snapshot)
    expected_changed = changed_paths(base, expected)
    problems = []
    check = preflight(expected, root)
    if not check["ok"]:
        problems.append(("stale", f"workspace does not match expected snapshot: {format_preflight(check)}"))
    if not report_paths:
        problems.append(("incomplete", "no reports supplied"))
    accepted = []
    for report_path in report_paths:
        try:
            report = json.loads(Path(report_path).read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError) as exc:
            problems.append(("incomplete", f"{report_path}: cannot read report: {exc}"))
            continue
        local = [(category, f"{report_path}: {message}")
                 for category, message in validate_report(
                     plan_data, report, snapshot, base_snapshot, signature, expected_changed)]
        if local:
            problems.extend(local)
        else:
            accepted.append({"report": str(report_path),
                             "machine": report["machine"]["id"],
                             "toolchain": report["toolchain"]["id"],
                             "run_key": report["run_key"],
                             "tests": report["tests"],
                             "performance": report["performance"]})
    ok = not problems
    result = {"ok": ok, "snapshot": snapshot, "changed_files": expected_changed,
              "reports": accepted, "errors": [{"kind": category, "message": message}
                                              for category, message in problems]}
    return result


def cmd_manifest(args):
    root = Path(args.root)
    if not root.is_dir():
        raise InputError(f"workspace root is not a directory: {args.root}")
    sources = [cli_root(item) for item in args.source]
    fixtures = [cli_root(item) for item in args.fixture]
    if not sources and not fixtures:
        raise InputError("provide at least one --source or --fixture root")
    excludes = sorted(set(DEFAULT_EXCLUDES) | set(args.exclude))
    manifest = scan_manifest(root, sources, fixtures, excludes)
    write_json(manifest, args.output)
    return 0


def cmd_preflight(args):
    expected = load_manifest(args.manifest)
    result = preflight(expected, args.root)
    if args.json:
        write_json({**result, "ok": result["ok"]}, "-")
    else:
        if result["ok"]:
            print(f"preflight ok: {result['snapshot']}")
        else:
            print(f"preflight failed: {format_preflight(result)}", file=sys.stderr)
    return 0 if result["ok"] else 1


def cmd_diff(args):
    old = load_manifest(args.old)
    new = load_manifest(args.new)
    details = diff_manifests(old, new)
    write_json({"changed_files": [item["path"] for item in details], "details": details}, "-")
    return 0


def cmd_run(args):
    state_dir = args.state_dir
    if not state_dir:
        state_dir = str(Path(args.root).resolve() / ".verify-state")
    return run_verification(args.root, args.plan, state_dir, args.report, args.review,
                            args.machine_id, args.toolchain_id)


def cmd_integrate(args):
    result = integrate_reports(args.root, args.plan, args.reports)
    if args.json:
        write_json(result, "-")
    elif result["ok"]:
        print(f"integrated {len(result['reports'])} report(s) for snapshot {result['snapshot']}")
        for item in result["reports"]:
            print(f"  {item['machine']} / {item['toolchain']}: {item['report']}")
    else:
        for error in result["errors"]:
            print(f"{error['kind']}: {error['message']}", file=sys.stderr)
    return 0 if result["ok"] else 1


def cmd_feedback(args):
    """Create a fresh local plan and report, preserving previous attempts."""
    root = Path.cwd()
    try:
        profile = json.loads(Path(args.profile).read_text(encoding="utf-8"))
    except (OSError, ValueError) as exc:
        raise InputError(f"cannot read feedback profile: {exc}") from exc
    if not isinstance(profile, dict) or set(profile) - {"source", "fixture", "commands"}:
        raise InputError("expected a feedback profile with source, fixture and commands")
    for key in ("source", "fixture"):
        paths = profile.get(key, [])
        if not isinstance(paths, list) or not all(isinstance(p, str) and p for p in paths):
            raise InputError(f"{key} must be a list of paths")
    snapshot = scan_manifest(root, profile.get("source", []), profile.get("fixture", []),
                             DEFAULT_EXCLUDES)
    commands = profile.get("commands")
    if isinstance(commands, list):
        for command in commands:
            argv = command.get("argv") if isinstance(command, dict) else None
            if isinstance(argv, list) and argv and argv[0] == "{python}":
                argv[0] = sys.executable
    state = root / ".verify-state"
    state.mkdir(exist_ok=True)
    attempt = Path(tempfile.mkdtemp(prefix="feedback-", dir=state))
    write_json(snapshot, attempt / "snapshot.json")
    plan = attempt / "plan.json"
    write_json({"schema": SCHEMA, "snapshot": "snapshot.json", "commands": commands}, plan)
    print(f"Evidence directory: {attempt}", file=sys.stderr)
    result = run_verification(root, plan, state, attempt / "report.json", None, feedback=True)
    print("Feedback failed" if result else "Feedback passed (local profile only)", file=sys.stderr)
    return result


def build_parser():
    parser = argparse.ArgumentParser(prog="verify", description="Cross-machine verification manifests and reports")
    sub = parser.add_subparsers(dest="command", required=True)

    feedback = sub.add_parser("feedback", help="snapshot and run a trusted local check profile")
    feedback.add_argument("profile")
    feedback.set_defaults(func=cmd_feedback)

    manifest = sub.add_parser("manifest", help="write a portable source and fixture manifest")
    manifest.add_argument("--root", default=".")
    manifest.add_argument("--source", action="append", default=[])
    manifest.add_argument("--fixture", action="append", default=[])
    manifest.add_argument("--exclude", action="append", default=[])
    manifest.add_argument("--output", default="-")
    manifest.set_defaults(func=cmd_manifest)

    pre = sub.add_parser("preflight", help="compare a workspace against an expected manifest")
    pre.add_argument("--root", default=".")
    pre.add_argument("--manifest", required=True)
    pre.add_argument("--json", action="store_true")
    pre.set_defaults(func=cmd_preflight)

    diff = sub.add_parser("diff", help="list changed paths between two manifests")
    diff.add_argument("--old", required=True)
    diff.add_argument("--new", required=True)
    diff.set_defaults(func=cmd_diff)

    run = sub.add_parser("run", help="preflight and run isolated verification commands")
    run.add_argument("--root", default=".")
    run.add_argument("--plan", required=True)
    run.add_argument("--state-dir")
    run.add_argument("--report", default="-")
    run.add_argument("--review")
    run.add_argument("--machine-id")
    run.add_argument("--toolchain-id")
    run.set_defaults(func=cmd_run)

    integrate = sub.add_parser("integrate", help="validate reports before accepting verification")
    integrate.add_argument("--root", default=".")
    integrate.add_argument("--plan", required=True)
    integrate.add_argument("--reports", nargs="+", required=True)
    integrate.add_argument("--json", action="store_true")
    integrate.set_defaults(func=cmd_integrate)
    return parser


def main(argv=None):
    parser = build_parser()
    args = parser.parse_args(argv)
    try:
        return args.func(args)
    except InputError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
