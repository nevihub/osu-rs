"""Reject false passes from incomplete cargo-mutants runs."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import mutate


class MutationTests(unittest.TestCase):
    def setUp(self):
        self.inventory = [{"name": "change operator"}]
        self.baseline = {"scenario": "Baseline", "summary": "Success"}
        self.mutant = {"scenario": {"Mutant": self.inventory[0]}, "summary": "CaughtMutant"}
        self.report = {"outcomes": [self.baseline, self.mutant], "caught": 1, "missed": 0,
                       "total_mutants": 1, "end_time": "finished"}
        self.passed = "test result: ok. 2 passed; 0 failed;"
        self.failed = "test result: FAILED. 1 passed; 1 failed;"

    def assess(self, status=0):
        def logs(row):
            return self.passed if row is self.baseline else self.failed

        return mutate.assess(self.inventory, self.report, logs, status)

    def test_confirmed_catch(self):
        self.assertEqual(self.assess(), {"caught": 1, "missed": 0, "survivors": []})

    def test_survivor(self):
        self.mutant["summary"] = "MissedMutant"
        self.report.update(missed=1, caught=0)
        self.assertEqual(self.assess(2)["survivors"], ["change operator"])
        with self.assertRaises(ValueError):
            self.assess(0)

    def test_invalid_or_incomplete(self):
        for summary in ("Timeout", "Unviable", "Success"):
            with self.subTest(summary=summary), self.assertRaises(ValueError):
                self.mutant["summary"] = summary
                self.assess()
        self.report["outcomes"].pop()
        with self.assertRaises(ValueError):
            self.assess()
        self.inventory.clear()
        with self.assertRaises(ValueError):
            self.assess()

    def test_no_tests_or_unrelated_failure(self):
        self.failed = "compiler crashed"
        with self.assertRaisesRegex(ValueError, "no confirmed"):
            self.assess()
        self.passed = "test result: ok. 0 passed;"
        with self.assertRaisesRegex(ValueError, "baseline"):
            self.assess()
