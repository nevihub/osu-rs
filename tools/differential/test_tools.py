"""Regression checks for the differential runner. No local player data required."""
import hashlib
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import campaign
import downstream
import fixtures
import input_trace
import live_input


class RunnerTests(unittest.TestCase):
    def test_inventory_distinguishes_the_worktree_marker_from_oracle_files(self):
        base = Path("reference/golden")
        with patch.object(Path, "iterdir", side_effect=[
                [base / ".worktree-copy.json", base / "unexpected.json"], [],
                [base / "live-input/240-NM.json"], []]), patch.object(Path, "is_file", return_value=True):
            self.assertEqual(list(fixtures.inventory()), [base / "unexpected.json", base / "live-input/240-NM.json"])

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

    def test_trace_is_required_on_both_sides_and_never_inherits_skips(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(campaign, "oracle") as oracle, \
                patch.object(campaign.subprocess, "run") as run, patch.dict(os.environ, OSU_RS_ALLOW_SKIP="1"):
            folder = Path(tmp)
            run.return_value.returncode = 0
            run.return_value.stdout = "1 of 1 judge files match\n2 passed"
            for trace in (False, True):
                campaign.compare("exe", folder, folder / "a.osu", folder / "a.frames.json", [], trace)
                self.assertEqual("--trace" in oracle.call_args.args, trace)
                env = run.call_args.kwargs["env"]
                self.assertEqual("OSU_DIFF_REQUIRE_INPUT" in env, trace)
                self.assertNotIn("OSU_RS_ALLOW_SKIP", env)
            run.return_value.stdout = "1 of 1 judge files match\n1 passed"
            with self.assertRaises(RuntimeError):
                campaign.compare("exe", folder, folder / "a.osu", folder / "a.frames.json", [], True)

    def test_collect_continues_but_fails_the_whole_run(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(campaign, "binary"), \
                patch.object(campaign.subprocess, "run"), patch.object(campaign, "run", side_effect=["mismatch", None]) as run, \
                patch.object(campaign.os, "chdir"), patch("sys.argv", ["campaign", tmp, "--collect", "--count", "1",
                                                                       "--maps", "generated", "--mods", "NM", "RX"]):
            with self.assertRaisesRegex(SystemExit, "Comparison failed for 1"):
                campaign.main()
            self.assertEqual(run.call_count, 2)

    def test_live_recheck_refuses_an_unidentified_capture(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp)
            (path / "240-NM.json").write_text("{}")
            with self.assertRaisesRegex(ValueError, "stale"):
                live_input.verify_identity(path)

    def test_recheck_requires_the_selected_file_and_preserves_capture(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(campaign, "binary", return_value="exe"), \
                patch.object(campaign.subprocess, "run") as run, patch.object(campaign.os, "chdir"), \
                patch("sys.argv", ["campaign", tmp, "--compare-only", "--count", "1", "--maps", "generated"]):
            folder = Path(tmp) / "2-generated-mixed-NM"
            folder.mkdir()
            (folder / "comparison.log").write_text("original")
            with self.assertRaises(FileNotFoundError):
                campaign.main()
            run.assert_not_called()
            (folder / "generated.NM.mixed.judge.json").write_text("{}")
            run.return_value.returncode = 0
            run.return_value.stdout = "1 of 1 judge files match\n2 passed"
            campaign.main()
            self.assertEqual(run.call_count, 1)
            self.assertEqual(run.call_args.args[0][0], "exe")
            self.assertEqual((folder / "comparison.log").read_text(), "original")
            self.assertIn("2 passed", (folder / "recheck.log").read_text())


class TraceTests(unittest.TestCase):
    def setUp(self):
        self.press = dict(kind="X_down", source="Raw", report_map_ms=100.2, assigned_map_ms=100.0,
                          dispatch_results=[{"index": 19}], judged_ms=0.1, render_start_ms=0.15,
                          present_return_ms=None, aim=[109, 369], mixed_sounds=[
                              dict(queued_ms=0.12, mix_ms=2, reported_device_delay_ms=1.3),
                              dict(queued_ms=0.13, mix_ms=2, reported_device_delay_ms=1.3)])
        trace = dict.fromkeys(input_trace.COUNTS, 0)
        trace.update(version=1, events=[self.press, dict(self.press, source="Winit"),
                                        dict(self.press, kind="X_up")], omitted_moves=42)
        self.play = dict(lazer_input_timing=True, raw_dropped=3, input_trace=trace, map="private song")

    def test_only_raw_presses_and_never_export_personal_fields(self):
        summary, = input_trace.summaries({"plays": [], "in_progress": self.play})
        self.assertEqual((summary["raw_presses"], summary["window_presses"]), (1, 1))
        self.assertEqual(summary["raw_with_mixed_sound"], 1)
        self.assertEqual(summary["ms"]["mix"], {"count": 2, "p50": 2, "p95": 2})
        self.assertEqual(summary["ms"]["assignment_minus_report"]["p50"], -0.2)
        self.assertIsNone(summary["ms"]["present_return"]["p95"])
        self.assertEqual(summary["counts"]["omitted_moves"], 42)
        self.assertEqual(summary["counts"]["raw_dropped"], 3)
        for field in ("private song", "aim", "X_down", "index"):
            self.assertNotIn(field, json.dumps(summary))

    def test_audio_and_presentation_have_independent_ordering(self):
        self.press["present_return_ms"] = 0.25
        self.assertEqual(input_trace.summarise(self.play)["ms"]["present_return"]["count"], 1)
        self.press["mixed_sounds"][1]["mix_ms"] = 0.11
        with self.assertRaisesRegex(ValueError, "out-of-order"):
            input_trace.summarise(self.play)

    def test_invalid_or_unavailable_input_is_never_zero_delay(self):
        with self.assertRaisesRegex(ValueError, "no traced plays"):
            input_trace.summaries({"plays": [{}]})
        self.press["judged_ms"] = float("nan")
        with self.assertRaisesRegex(ValueError, "invalid timestamp"):
            input_trace.summarise(self.play)


if __name__ == "__main__":
    unittest.main()
