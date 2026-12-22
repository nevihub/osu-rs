"""Regression checks for the differential runner. No local player data required."""
import hashlib
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import campaign
import downstream
import fixtures


class RunnerTests(unittest.TestCase):
    def test_direct_transitive_and_cyclic_dependencies(self):
        packages = [dict(name=name, dependencies=[dict(name=d) for d in deps])
                    for name, deps in [("core", []), ("judge", ["core"]), ("app", ["judge", "ui"]),
                                       ("ui", ["app"]), ("unrelated", [])]]
        self.assertEqual(downstream.affected(packages, ["core"]), ["app", "core", "judge", "ui"])
        with self.assertRaises(ValueError):
            downstream.affected(packages, ["renamed"])

    def test_missing_changed_and_unlisted_are_fatal(self):
        with tempfile.TemporaryDirectory() as tmp:
            item = Path(tmp) / "a.judge.json"
            lock = [hashlib.sha256(b"ok").hexdigest() + "  " + str(item)]
            with patch.object(fixtures, "inventory", return_value=[item]):
                with self.assertRaisesRegex(ValueError, "missing"):
                    fixtures.check(lock)
                item.write_bytes(b"bad")
                with self.assertRaisesRegex(ValueError, "changed"):
                    fixtures.check(lock)
                item.write_bytes(b"ok")
                fixtures.check(lock)
            with patch.object(fixtures, "inventory", return_value=[item, Path(tmp) / "extra.json"]):
                with self.assertRaisesRegex(ValueError, "unlisted"):
                    fixtures.check(lock)

    def test_seeded_charts_are_reproducible(self):
        self.assertEqual(campaign.chart(73), campaign.chart(73))
        self.assertNotEqual(campaign.chart(73), campaign.chart(74))

    def test_reduction_preserves_both_endpoints_and_interacting_inputs(self):
        frames = list(range(200))
        reduced = campaign.shrink(frames, lambda seq: 47 in seq and 139 in seq)
        self.assertEqual(reduced, [0, 47, 139, 199])
        self.assertEqual(len(frames), 200)

    def test_infrastructure_failure_cannot_become_a_reproducer(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(campaign, "oracle"), patch.object(campaign.subprocess, "run") as run:
            folder = Path(tmp)
            run.return_value.returncode = 101
            run.return_value.stdout = "FAIL missing fixture"
            with self.assertRaises(RuntimeError):
                campaign.compare("exe", folder, folder / "a.osu", folder / "a.frames.json", [])


if __name__ == "__main__":
    unittest.main()
