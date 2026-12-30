"""Exercise the agent feedback loop in a disposable, non-Git project."""
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


class FeedbackTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        (self.root / "value").write_text("broken")

    def run_profile(self, commands, expected):
        profile = {"source": ["."], "commands": commands}
        (self.root / "checks.json").write_text(json.dumps(profile))
        proc = subprocess.run([sys.executable, "-I", str(Path(__file__).with_name("verify.py").resolve()),
                               "feedback", "checks.json"], cwd=self.root, text=True, capture_output=True)
        self.assertEqual(proc.returncode, expected, proc.stderr)
        return proc.stderr

    def test_repair_preserves_failed_evidence(self):
        check = {"id": "behavior", "argv": ["{python}", "-I", "-c",
                 "import sys; sys.exit(0 if open('value').read() == 'fixed' else 'wrong value')"]}
        self.assertIn("wrong value", self.run_profile([check], 1))
        (self.root / "value").write_text("fixed")
        self.assertIn("behavior: passed", self.run_profile([check], 0))
        reports = [json.loads(p.read_text(encoding="utf-8"))
                   for p in self.root.glob(".verify-state/feedback-*/report.json")]
        self.assertCountEqual([r["ok"] for r in reports], [False, True])
        self.assertEqual(len({r["snapshot"] for r in reports}), 2)

    def test_missing_command_and_empty_plan(self):
        self.assertIn("missing: failed", self.run_profile([{"id": "missing",
                      "argv": ["no-such-check-012345"]}], 1))
        self.assertIn("non-empty", self.run_profile([], 2))

    def test_mutated_source_stops_run(self):
        checks = [{"id": "edit", "argv": ["{python}", "-c", "open('value','w').write('changed')"]},
                  {"id": "later", "argv": ["{python}", "-c", "open('later','w').close()"]}]
        self.assertIn("snapshot drift", self.run_profile(checks, 1))
        self.assertFalse((self.root / "later").exists())

    def test_no_test_summary_is_not_a_pass(self):
        self.run_profile([{"id": "tests", "kind": "test",
                           "argv": ["{python}", "-c", "print('ok')"]}], 1)

    def test_empty_unittest_suite_fails_even_on_exit_zero(self):
        check = {"id": "suite", "kind": "test", "parser": "unittest",
                 "argv": ["{python}", "-I", "-m", "unittest", "discover"]}
        self.run_profile([check], 1)
        (self.root / "test_example.py").write_text(
            "import unittest\nclass Example(unittest.TestCase):\n    def test_one(self): self.assertEqual(1+1, 2)\n")
        self.run_profile([check], 0)

    def test_quick_profile_tracks_architecture_inputs(self):
        here = Path(__file__).resolve().parent
        profile = json.loads((here / "quick.json").read_text())
        args = [sys.executable, "-I", str(here / "verify.py")]
        inputs = ("docs/ARCHITECTURE.md", "docs/architecture/MAP.md",
                  "docs/architecture/README.md", "docs/architecture/osu-ui.md")
        for path in (*profile["source"], *inputs):
            target = self.root / path
            if path == "docs/architecture":
                target.mkdir(parents=True, exist_ok=True)
                continue
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_text("baseline")
        manifest = self.root / "snapshot.json"
        subprocess.run([*args, "manifest", "--root", ".", "--output", str(manifest),
                        *[arg for path in profile["source"] for arg in ("--source", path)]],
                       cwd=self.root, check=True, capture_output=True)
        for path in inputs:
            with self.subTest(path=path):
                target = self.root / path
                target.write_text("modified")
                check = subprocess.run([*args, "preflight", "--root", ".", "--manifest", str(manifest)],
                                       cwd=self.root, capture_output=True, text=True)
                self.assertEqual(check.returncode, 1, check.stderr)
                self.assertIn(path, check.stderr)
                target.write_text("baseline")
