"""Tests for tools/verify/verify.py. Run: python3 -I tools/verify/test_verify.py"""

import copy
import hashlib
import json
import os
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
from pathlib import Path

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import verify as v  # noqa: E402

VERIFY = HERE / "verify.py"


def cli(*args, cwd=None):
    return subprocess.run([sys.executable, "-I", "-B", str(VERIFY), *map(str, args)],
                          cwd=cwd, capture_output=True, text=True)


def write_manifest(path, manifest):
    body = {key: manifest[key] for key in ("schema", "kind", "scope", "source", "fixtures")}
    data = {**body, "snapshot": v.sha256_hex(v.canonical_json(body))}
    Path(path).write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
    return data


class TempManifestCase(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.base = Path(self.tmp.name)
        self.root = self.base / "root"
        (self.root / "src").mkdir(parents=True)
        (self.root / "fixtures").mkdir()
        (self.root / "src" / "a.txt").write_bytes(b"hello\nworld\n")
        (self.root / "src" / "b.bin").write_bytes(b"\x00\xff\r\n")
        (self.root / "fixtures" / "f.txt").write_bytes(b"one\ntwo\n")
        (self.root / "fixtures" / "f.bin").write_bytes(b"\x00\x01\r\n")

    def tearDown(self):
        self.tmp.cleanup()

    def manifest_cli(self, name="m.json"):
        out = self.base / name
        result = cli("manifest", "--root", self.root, "--source", "src",
                     "--fixture", "fixtures", "--output", out)
        self.assertEqual(result.returncode, 0, result.stderr)
        return out

    def test_source_text_normalizes_line_endings_and_fixtures_are_exact(self):
        first_path = self.manifest_cli("m1.json")
        first = json.loads(first_path.read_text())
        self.assertEqual(first["source"][0]["kind"], "text")
        self.assertEqual(first["source"][1]["kind"], "binary")
        self.assertEqual(first["fixtures"][0]["kind"], "fixture")
        (self.root / "src" / "a.txt").write_bytes(b"hello\r\nworld\r\n")
        second = json.loads(self.manifest_cli("m2.json").read_text())
        self.assertEqual(first["snapshot"], second["snapshot"])
        self.assertEqual(v.compare_manifests(first, second)["ok"], True)
        (self.root / "fixtures" / "f.txt").write_bytes(b"one\r\ntwo\r\n")
        third = json.loads(self.manifest_cli("m3.json").read_text())
        self.assertNotEqual(first["snapshot"], third["snapshot"])
        diff = v.diff_manifests(first, third)
        self.assertEqual(diff, [{"path": "fixtures/f.txt", "status": "modified", "category": "fixture"}])
        (self.root / "src" / "b.bin").write_bytes(b"\x00\xff\r\n\x00")
        fourth = json.loads(self.manifest_cli("m4.json").read_text())
        self.assertNotEqual(first["snapshot"], fourth["snapshot"])
        self.assertEqual(v.entry_for_bytes(b"a\r\nb", "source")["sha256"],
                         v.entry_for_bytes(b"a\nb", "source")["sha256"])
        self.assertNotEqual(v.entry_for_bytes(b"a\r\nb", "fixture")["sha256"],
                            v.entry_for_bytes(b"a\nb", "fixture")["sha256"])
        self.assertEqual(v.entry_for_bytes(b"\x00a\r\n", "source")["kind"], "binary")
        self.assertEqual(v.entry_for_bytes(b"\x00a\r\n", "source")["sha256"],
                         hashlib.sha256(b"\x00a\r\n").hexdigest())

    def test_displayed_manifest_diff_reports_added_removed_and_modified(self):
        old_path = self.manifest_cli("old.json")
        old = json.loads(old_path.read_text())
        (self.root / "src" / "a.txt").write_bytes(b"changed\n")
        (self.root / "src" / "b.bin").unlink()
        (self.root / "src" / "new.txt").write_bytes(b"new\n")
        new = json.loads(self.manifest_cli("new.json").read_text())
        result = cli("diff", "--old", old_path, "--new", self.base / "new.json")
        self.assertEqual(result.returncode, 0, result.stderr)
        data = json.loads(result.stdout)
        self.assertEqual(data["changed_files"], ["src/a.txt", "src/b.bin", "src/new.txt"])
        self.assertEqual({item["path"]: item["status"] for item in data["details"]},
                         {"src/a.txt": "modified", "src/b.bin": "removed", "src/new.txt": "added"})
        self.assertTrue(old["snapshot"])

    def test_safe_relative_paths_and_manifest_validation(self):
        for bad in ("/abs", "../x", "a/../b", "a//b", r"a\b", "C:/x", "a/\x00b", "", ".", "./a"):
            with self.assertRaises(v.InputError, msg=bad):
                v.validate_relpath(bad)
        self.assertEqual(v.validate_relpath("a/b.txt"), "a/b.txt")
        self.assertEqual(v.validate_root("."), ".")
        manifest_path = self.manifest_cli()
        data = json.loads(manifest_path.read_text())
        tampered = copy.deepcopy(data)
        tampered["source"][0]["sha256"] = "0" * 64
        with self.assertRaisesRegex(v.InputError, "snapshot"):
            v.validate_manifest(tampered)
        unsafe = copy.deepcopy(data)
        unsafe["source"][0]["path"] = "../escape.txt"
        write_manifest(manifest_path, unsafe)
        with self.assertRaisesRegex(v.InputError, "unsafe|relative"):
            v.load_manifest(manifest_path)
        outside = copy.deepcopy(data)
        outside["source"][0]["path"] = "other/file.txt"
        write_manifest(manifest_path, outside)
        with self.assertRaisesRegex(v.InputError, "outside"):
            v.load_manifest(manifest_path)

    def test_manifest_rejects_symlinks_in_roots(self):
        outside = self.base / "outside.txt"
        outside.write_text("secret\n", encoding="utf-8")
        link = self.root / "src" / "link.txt"
        try:
            link.symlink_to(outside)
        except OSError:
            self.skipTest("symlinks unsupported")
        result = cli("manifest", "--root", self.root, "--source", "src",
                     "--fixture", "fixtures", "--output", self.base / "bad.json")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("symlink", result.stderr)

    def test_preflight_reports_changed_missing_unlisted_and_rejects_stale(self):
        manifest_path = self.manifest_cli()
        result = cli("preflight", "--root", self.root, "--manifest", manifest_path, "--json")
        self.assertEqual(result.returncode, 0, result.stderr)
        data = json.loads(result.stdout)
        self.assertTrue(data["ok"])
        self.assertEqual(data["changed"], [])
        (self.root / "src" / "a.txt").write_bytes(b"other\n")
        (self.root / "fixtures" / "f.bin").unlink()
        (self.root / "src" / "unlisted.txt").write_bytes(b"new\n")
        result = cli("preflight", "--root", self.root, "--manifest", manifest_path, "--json")
        self.assertEqual(result.returncode, 1)
        data = json.loads(result.stdout)
        self.assertFalse(data["ok"])
        self.assertEqual([x["path"] for x in data["changed"]], ["src/a.txt"])
        self.assertEqual([x["path"] for x in data["missing"]], ["fixtures/f.bin"])
        self.assertEqual([x["path"] for x in data["unlisted"]], ["src/unlisted.txt"])
        (self.root / "src" / "a.txt").write_bytes(b"hello\r\nworld\r\n")
        (self.root / "src" / "unlisted.txt").unlink()
        (self.root / "fixtures" / "f.bin").write_bytes(b"\x00\x01\r\n")
        result = cli("preflight", "--root", self.root, "--manifest", manifest_path, "--json")
        self.assertEqual(result.returncode, 0, result.stdout)


class ParserTests(unittest.TestCase):
    def test_test_output_parsers(self):
        self.assertEqual(v.parse_tests("nextest", "Summary [ 0.1s] 3 tests run: 3 passed, 0 skipped"),
                         {"passed": 3, "failed": 0, "skipped": 0, "total": 3, "parser": "nextest"})
        self.assertEqual(v.parse_tests("auto", "Summary [ 1s] 4 tests run: 3 passed, 1 failed, 1 skipped"),
                         {"passed": 3, "failed": 1, "skipped": 1, "total": 5, "parser": "nextest"})
        cargo = ("test result: ok. 2 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.1s\n"
                 "test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.2s\n")
        self.assertEqual(v.parse_tests("cargo-test", cargo),
                         {"passed": 6, "failed": 0, "skipped": 1, "total": 7, "parser": "cargo-test"})
        self.assertEqual(v.parse_tests("pytest", "===== 2 passed, 1 failed, 1 skipped in 0.12s ====="),
                         {"passed": 2, "failed": 1, "skipped": 1, "total": 4, "parser": "pytest"})
        with self.assertRaises(v.ParseError):
            v.parse_tests("auto", "nothing that looks like a test summary")

    def test_performance_parsers_and_budgets(self):
        specs = [{"name": "frame_ms", "pattern": r"frame_ms=([0-9.]+)",
                  "budget_min": None, "budget_max": 5.0}]
        metrics = v.parse_performance(specs, "frame_ms=7.0\nframe_ms=4.25\n")
        self.assertEqual(metrics[0]["value"], 4.25)
        self.assertTrue(metrics[0]["ok"])
        over = v.parse_performance(specs, "frame_ms=7.5")
        self.assertFalse(over[0]["ok"])
        with self.assertRaises(v.ParseError):
            v.parse_performance(specs, "nothing here")
        with self.assertRaises(v.ParseError):
            v.parse_performance([{"name": "x", "pattern": r"x=(\S+)", "budget_min": 0, "budget_max": None}], "x=nan")


class RunCase(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.base = Path(self.tmp.name)
        self.root = self.base / "root"
        (self.root / "src").mkdir(parents=True)
        (self.root / "fixtures").mkdir()
        (self.root / "src" / "a.txt").write_bytes(b"alpha\n")
        (self.root / "fixtures" / "f.json").write_bytes(b"{}\n")
        self.base_snapshot = self.base / "base.json"
        self.snapshot = self.base / "snapshot.json"
        self.plan = self.base / "plan.json"
        self.state = self.base / "state"
        self.report = self.base / "report.json"
        result = cli("manifest", "--root", self.root, "--source", "src", "--fixture", "fixtures",
                     "--output", self.base_snapshot)
        self.assertEqual(result.returncode, 0, result.stderr)
        (self.root / "src" / "a.txt").write_bytes(b"beta\n")
        (self.root / "src" / "extra.py").write_bytes(b"print('x')\n")
        result = cli("manifest", "--root", self.root, "--source", "src", "--fixture", "fixtures",
                     "--output", self.snapshot)
        self.assertEqual(result.returncode, 0, result.stderr)

    def tearDown(self):
        self.tmp.cleanup()

    def default_commands(self):
        return [
            {"id": "tests", "kind": "test", "argv": [
                sys.executable, "-c",
                "print('Summary [ 0.01s] 3 tests run: 3 passed, 0 skipped')"]},
            {"id": "perf", "kind": "performance", "argv": [
                sys.executable, "-c", "print('frame_ms=4.25 speed=10')"],
             "metrics": [
                 {"name": "frame_ms", "pattern": r"frame_ms=([0-9.]+)", "budget_max": 5.0},
                 {"name": "speed", "pattern": r"speed=([0-9.]+)", "budget_min": 1, "budget_max": 20}]},
            {"id": "lint", "kind": "command", "argv": [
                sys.executable, "-c", "print('lint ok')"]},
        ]

    def write_plan(self, commands, review=None):
        plan = {"schema": 1, "kind": "verify-plan", "snapshot": "snapshot.json",
                "base_snapshot": "base.json", "commands": commands}
        if review is not None:
            plan["review"] = review
        self.plan.write_text(json.dumps(plan, indent=2) + "\n", encoding="utf-8")

    def run_cli(self, commands=None, *, report_name="report.json", review=None,
                review_required=False, machine="machine-a", toolchain="toolchain-1"):
        self.write_plan(commands or self.default_commands(),
                        {"required": True} if review_required else review)
        target = self.base / report_name
        args = [sys.executable, "-I", "-B", str(VERIFY), "run", "--root", self.root,
                "--plan", self.plan, "--state-dir", self.state, "--report", target,
                "--machine-id", machine, "--toolchain-id", toolchain]
        if review is not None and review_required:
            args += ["--review", review]
        result = subprocess.run(args, cwd=self.base, capture_output=True, text=True)
        return result, target

    def integrate(self, *reports, root=None):
        args = ["integrate", "--root", root or self.root, "--plan", self.plan,
                "--reports", *[str(path) for path in reports], "--json"]
        result = cli(*args, cwd=self.base)
        data = json.loads(result.stdout) if result.stdout.strip().startswith("{") else None
        return result, data

    def valid_report(self, **kwargs):
        result, path = self.run_cli(**kwargs)
        self.assertEqual(result.returncode, 0, result.stderr)
        return json.loads(path.read_text()), path

    def write_report(self, name, data):
        path = self.base / name
        path.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
        return path

    def assert_integration_error(self, report_data, kind, needle=""):
        path = self.write_report("tampered.json", report_data)
        result, data = self.integrate(path)
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertFalse(data["ok"])
        matches = [item for item in data["errors"] if item["kind"] == kind and needle in item["message"]]
        self.assertTrue(matches, f"expected {kind!r} with {needle!r}, got {data['errors']}")

    def test_run_report_has_sections_and_is_keyed_by_machine_toolchain_snapshot(self):
        report, path = self.valid_report()
        snapshot = json.loads(self.snapshot.read_text())["snapshot"]
        self.assertEqual(report["snapshot"], snapshot)
        self.assertEqual(report["changed_files"], ["src/a.txt", "src/extra.py"])
        self.assertEqual(report["machine"]["id"], "machine-a")
        self.assertEqual(report["toolchain"]["id"], "toolchain-1")
        expected_key = v.run_key("machine-a", "toolchain-1", snapshot)
        self.assertEqual(report["run_key"], expected_key)
        self.assertEqual(Path(report["target_dir"]), self.state.resolve() / "target" / expected_key)
        self.assertEqual(Path(report["cache_dir"]), self.state.resolve() / "cache" / expected_key)
        self.assertTrue(Path(report["target_dir"]).is_dir())
        self.assertTrue(Path(report["cache_dir"]).is_dir())
        self.assertNotEqual(report["target_dir"], report["cache_dir"])
        self.assertEqual([item["id"] for item in report["commands"]], ["tests", "perf", "lint"])
        self.assertTrue(all(item["status"] == "passed" for item in report["commands"]))
        self.assertTrue(all(len(item["stdout_sha256"]) == 64 for item in report["commands"]))
        self.assertEqual(report["tests"], {"passed": 3, "failed": 0, "skipped": 0})
        self.assertEqual([(item["command"], item["name"], item["value"], item["ok"])
                          for item in report["performance"]],
                         [("perf", "frame_ms", 4.25, True), ("perf", "speed", 10.0, True)])
        self.assertEqual(report["review"], {"required": False, "status": "not_required", "ok": True})
        self.assertTrue(report["ok"])

        report_b, path_b = self.valid_report(report_name="report-b.json", machine="machine-b")
        self.assertNotEqual(report_b["run_key"], report["run_key"])
        self.assertNotEqual(report_b["target_dir"], report["target_dir"])
        self.assertNotEqual(report_b["cache_dir"], report["cache_dir"])
        self.assertTrue(Path(report_b["target_dir"]).is_dir())

    def test_real_nextest_summary_keeps_skips_outside_executed_count(self):
        summary = "     Summary [ 118.919s] 1746 tests run: 1746 passed (2 slow), 15 skipped"
        self.assertEqual(v.parse_nextest(summary), {"passed": 1746, "failed": 0, "skipped": 15})
        with self.assertRaises(v.ParseError):
            v.parse_nextest(summary.replace("1746 tests", "1761 tests"))

    def test_command_drift_invalidates_report_and_stops_later_commands(self):
        command = "from pathlib import Path; Path('src/a.txt').write_text('changed')"
        result, path = self.run_cli([
            {"id": "change", "kind": "command", "argv": [sys.executable, "-c", command]},
            self.default_commands()[0]])
        self.assertEqual(result.returncode, 1)
        self.assertIn("snapshot drift after command", result.stderr)
        report = json.loads(path.read_text())
        self.assertFalse(report["ok"])
        self.assertEqual(len(report["commands"]), 1)
        report["ok"] = True
        self.assert_integration_error(report, "failing", "report has failures")

    @patch.dict(os.environ, {"OSU_RS_ALLOW_SKIP": "1", "OSU_JUDGE_FILTER": "one"})
    def test_run_exposes_isolated_env_inside_commands(self):
        code = (
            "import os, pathlib\n"
            "assert 'OSU_RS_ALLOW_SKIP' not in os.environ and 'OSU_JUDGE_FILTER' not in os.environ\n"
            "keys = ['CARGO_TARGET_DIR', 'VERIFY_CACHE_DIR', 'XDG_CACHE_HOME', 'PYTHONPYCACHEPREFIX']\n"
            "for key in keys:\n"
            "    assert pathlib.Path(os.environ[key]).is_dir(), key\n"
            "assert os.environ['CARGO_TARGET_DIR'] != os.environ['VERIFY_CACHE_DIR']\n"
            "assert os.environ['XDG_CACHE_HOME'] == os.environ['VERIFY_CACHE_DIR']\n"
            "print('Summary [ 0.0s] 1 test run: 1 passed, 0 skipped')\n"
        )
        result, path = self.run_cli([
            {"id": "env-check", "kind": "test", "argv": [sys.executable, "-c", code]}])
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads(path.read_text())
        self.assertTrue(report["ok"])

    def test_review_required_accepts_matching_and_rejects_bad_reviews(self):
        result, path = self.run_cli(review_required=True, review=None)
        self.assertEqual(result.returncode, 1)
        report = json.loads(path.read_text())
        self.assertEqual(report["review"]["status"], "missing")
        self.assertFalse(report["review"]["ok"])
        self.assertFalse(report["ok"])

        snapshot = json.loads(self.snapshot.read_text())["snapshot"]
        changed = ["src/a.txt", "src/extra.py"]
        review = {"reviewer": "astra-6.3", "verdict": "approved", "snapshot": snapshot,
                  "changed_files": changed, "findings": []}
        review_path = self.base / "review.json"
        review_path.write_text(json.dumps(review) + "\n", encoding="utf-8")
        result, path = self.run_cli(report_name="approved.json", review=review_path,
                                    review_required=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads(path.read_text())
        self.assertEqual(report["review"]["status"], "approved")
        self.assertTrue(report["review"]["ok"])
        self.assertTrue(report["ok"])

        for name, patch, expected_status in (
            ("stale-review.json", {"snapshot": "0" * 64}, "stale"),
            ("wrong-files-review.json", {"changed_files": ["src/a.txt"]}, "mismatched"),
            ("rejected-review.json", {"verdict": "rejected"}, "rejected"),
        ):
            bad = dict(review, **patch)
            bad_path = self.base / name
            bad_path.write_text(json.dumps(bad) + "\n", encoding="utf-8")
            result, bad_report = self.run_cli(report_name=name.replace(".json", ".report.json"),
                                              review=bad_path, review_required=True)
            self.assertEqual(result.returncode, 1, name)
            data = json.loads(bad_report.read_text())
            self.assertEqual(data["review"]["status"], expected_status)
            self.assertFalse(data["ok"])

    def test_integration_accepts_cross_machine_reports(self):
        report_a, path_a = self.valid_report(machine="machine-a", report_name="report-a.json")
        report_b, path_b = self.valid_report(machine="machine-b", toolchain="toolchain-2",
                                             report_name="report-b.json")
        result, data = self.integrate(path_a, path_b)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertTrue(data["ok"])
        self.assertEqual(len(data["reports"]), 2)
        self.assertEqual({item["machine"] for item in data["reports"]}, {"machine-a", "machine-b"})
        self.assertEqual(data["changed_files"], ["src/a.txt", "src/extra.py"])
        self.assertEqual(report_a["tests"], report_b["tests"])

    def test_integration_rejects_stale_reports_and_stale_workspace(self):
        report, path = self.valid_report()
        stale = copy.deepcopy(report)
        stale["snapshot"] = "0" * 64
        self.assert_integration_error(stale, "stale", "snapshot")
        stale_plan = copy.deepcopy(report)
        stale_plan["plan_sha256"] = "0" * 64
        self.assert_integration_error(stale_plan, "stale", "plan")
        stale_base = copy.deepcopy(report)
        stale_base["base_snapshot"] = "0" * 64
        self.assert_integration_error(stale_base, "stale", "base_snapshot")
        (self.root / "src" / "a.txt").write_bytes(b"drifted\n")
        result, data = self.integrate(path)
        self.assertEqual(result.returncode, 1)
        self.assertTrue(any(item["kind"] == "stale" and "workspace" in item["message"]
                            for item in data["errors"]))
        self.assert_integration_error(report, "stale", "workspace")

    def test_integration_rejects_mismatched_reports(self):
        report, path = self.valid_report()
        changed = copy.deepcopy(report)
        changed["changed_files"] = []
        self.assert_integration_error(changed, "mismatched", "changed_files")
        key = copy.deepcopy(report)
        key["run_key"] = "0" * 32
        self.assert_integration_error(key, "mismatched", "run_key")
        machine = copy.deepcopy(report)
        machine["machine"]["id"] = "other-machine"
        self.assert_integration_error(machine, "mismatched", "run_key")
        dirs = copy.deepcopy(report)
        dirs["cache_dir"] = dirs["target_dir"]
        self.assert_integration_error(dirs, "mismatched", "distinct")
        argv = copy.deepcopy(report)
        argv["commands"][0]["argv"] = ["python3", "-c", "print('different')"]
        self.assert_integration_error(argv, "mismatched", "argv")
        budget = copy.deepcopy(report)
        budget["commands"][1]["performance"]["metrics"][0]["budget_max"] = 99.0
        self.assert_integration_error(budget, "mismatched", "budget")
        unsafe = copy.deepcopy(report)
        unsafe["changed_files"] = ["../escape"]
        self.assert_integration_error(unsafe, "mismatched", "unsafe")

    def test_integration_rejects_incomplete_reports(self):
        report, path = self.valid_report()
        no_tests = copy.deepcopy(report)
        del no_tests["tests"]
        self.assert_integration_error(no_tests, "incomplete", "tests")
        no_summary = copy.deepcopy(report)
        no_summary["commands"][0]["tests"] = None
        self.assert_integration_error(no_summary, "incomplete", "test summary")
        no_command = copy.deepcopy(report)
        no_command["commands"] = no_command["commands"][:-1]
        self.assert_integration_error(no_command, "incomplete", "missing command outcomes")
        no_metric = copy.deepcopy(report)
        no_metric["commands"][1]["performance"]["metrics"] = []
        self.assert_integration_error(no_metric, "incomplete", "performance metrics")
        no_machine = copy.deepcopy(report)
        del no_machine["machine"]
        self.assert_integration_error(no_machine, "incomplete", "machine")
        no_review = copy.deepcopy(report)
        del no_review["review"]
        self.assert_integration_error(no_review, "incomplete", "review")
        no_changed = copy.deepcopy(report)
        del no_changed["changed_files"]
        self.assert_integration_error(no_changed, "incomplete", "changed_files")
        no_output_hash = copy.deepcopy(report)
        del no_output_hash["commands"][0]["output_sha256"]
        self.assert_integration_error(no_output_hash, "incomplete", "output_sha256")
        no_duration = copy.deepcopy(report)
        del no_duration["duration_ms"]
        self.assert_integration_error(no_duration, "incomplete", "duration_ms")

    def test_integration_checks_required_review_outcome(self):
        snapshot = json.loads(self.snapshot.read_text())["snapshot"]
        review = {"reviewer": "astra-6.3", "verdict": "approved", "snapshot": snapshot,
                  "changed_files": ["src/a.txt", "src/extra.py"], "findings": []}
        review_path = self.base / "required-review.json"
        review_path.write_text(json.dumps(review) + "\n", encoding="utf-8")
        result, path = self.run_cli(report_name="reviewed.json", review=review_path,
                                    review_required=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        report = json.loads(path.read_text())
        good, data = self.integrate(path)
        self.assertEqual(good.returncode, 0, good.stdout + good.stderr)
        self.assertTrue(data["ok"])

        stale_review = copy.deepcopy(report)
        stale_review["review"]["snapshot"] = "0" * 64
        self.assert_integration_error(stale_review, "stale", "review snapshot")
        wrong_files = copy.deepcopy(report)
        wrong_files["review"]["changed_files"] = ["src/a.txt"]
        self.assert_integration_error(wrong_files, "mismatched", "review.changed_files")
        rejected = copy.deepcopy(report)
        rejected["review"]["verdict"] = "rejected"
        rejected["review"]["status"] = "rejected"
        self.assert_integration_error(rejected, "failing", "review verdict")
        missing = copy.deepcopy(report)
        missing["review"] = {"required": False, "status": "not_required", "ok": True}
        self.assert_integration_error(missing, "incomplete", "review")

    def test_run_and_integration_reject_real_failures_and_self_attested_green(self):
        failing = self.default_commands()
        failing[0]["argv"] = [sys.executable, "-c",
                              "print('Summary [ 0.01s] 4 tests run: 2 passed, 2 failed, 0 skipped')"]
        result, path = self.run_cli(commands=failing, report_name="failing.json")
        self.assertEqual(result.returncode, 1)
        report = json.loads(path.read_text())
        self.assertFalse(report["ok"])
        self.assertEqual(report["tests"], {"passed": 2, "failed": 2, "skipped": 0})
        self.assertEqual(report["commands"][0]["status"], "failed")
        result, data = self.integrate(path)
        self.assertEqual(result.returncode, 1)
        self.assertTrue(any(item["kind"] == "failing" and "failed" in item["message"]
                            for item in data["errors"]))

        forged = copy.deepcopy(report)
        forged["ok"] = True
        forged["commands"][0]["status"] = "passed"
        self.assert_integration_error(forged, "mismatched", "contradicts")
        self.assert_integration_error(forged, "failing", "tests failed")

        nonzero = self.default_commands()
        nonzero[2]["argv"] = [sys.executable, "-c", "import sys; print('bad'); sys.exit(3)"]
        result, path = self.run_cli(commands=nonzero, report_name="nonzero.json")
        self.assertEqual(result.returncode, 1)
        nonzero_report = json.loads(path.read_text())
        self.assertFalse(nonzero_report["ok"])
        self.assert_integration_error(nonzero_report, "failing", "exit code 3")

        over = self.default_commands()
        over[1]["argv"] = [sys.executable, "-c", "print('frame_ms=9.5 speed=10')"]
        result, path = self.run_cli(commands=over, report_name="over.json")
        self.assertEqual(result.returncode, 1)
        over_report = json.loads(path.read_text())
        self.assertFalse(over_report["ok"])
        self.assertFalse(over_report["performance"][0]["ok"])
        self.assert_integration_error(over_report, "failing", "outside budget")

    def test_run_refuses_preflight_drift_before_commands(self):
        self.write_plan(self.default_commands())
        (self.root / "src" / "a.txt").write_bytes(b"drifted\n")
        target = self.base / "never-written.json"
        result = subprocess.run(
            [sys.executable, "-I", "-B", str(VERIFY), "run", "--root", str(self.root),
             "--plan", str(self.plan), "--state-dir", str(self.state), "--report", str(target),
             "--machine-id", "machine-a", "--toolchain-id", "toolchain-1"],
            cwd=self.base, capture_output=True, text=True)
        self.assertEqual(result.returncode, 1)
        self.assertIn("preflight failed", result.stderr)
        self.assertFalse(target.exists())

    def test_plan_validation_negative_cases(self):
        bad_plans = [
            {"schema": 1, "snapshot": "snapshot.json", "commands": []},
            {"schema": 1, "snapshot": "snapshot.json",
             "commands": [{"id": "a", "argv": ["x"]}, {"id": "a", "argv": ["y"]}]},
            {"schema": 1, "snapshot": "snapshot.json", "commands": [{"id": "a", "argv": []}]},
            {"schema": 1, "snapshot": "snapshot.json",
             "commands": [{"id": "a", "kind": "test", "argv": ["x"], "parser": "bogus"}]},
            {"schema": 1, "snapshot": "snapshot.json",
             "commands": [{"id": "a", "kind": "performance", "argv": ["x"], "metrics": []}]},
            {"schema": 1, "snapshot": "snapshot.json",
             "commands": [{"id": "a", "kind": "performance", "argv": ["x"],
                           "metrics": [{"name": "m", "pattern": "no-group"}]}]},
            {"schema": 1, "snapshot": "snapshot.json",
             "commands": [{"id": "a", "argv": ["x"], "unknown": 1}]},
            {"schema": 1, "snapshot": "snapshot.json",
             "commands": [{"id": "a", "argv": ["x"]}], "review": {"required": "yes"}},
        ]
        for index, plan in enumerate(bad_plans):
            path = self.base / f"bad-plan-{index}.json"
            path.write_text(json.dumps(plan), encoding="utf-8")
            with self.assertRaises(v.InputError, msg=str(plan)):
                v.load_plan(path)


if __name__ == "__main__":
    unittest.main()
