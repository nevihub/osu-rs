"""Tests for the cross-platform reader of completed play diagnostics."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import diag_summary as ds


def diagnostic():
    slow = dict.fromkeys(ds.FIELDS, 0)
    slow.update(sequence=2, gap_us=5000, outside_frame_us=1000, before_work_us=100, acquire_us=3600, work_us=300,
                render_us=125, present_us=45, draws=16)
    other = dict(slow, sequence=1, gap_us=3400, outside_frame_us=0, acquire_us=100, work_us=3200)
    play = {
        "wall_ms": 20000, "cpu_ms": 11000, "skin": {"name": "private skin"},
        "outcome": "exit", "rate": 1.0, "watch_mode": True, "mods": "",
        "scenario": {"start_at_ms": 5000, "exit_after_s": 20, "auto": True, "mute": True},
        "map": {"title": "private title", "md5": "ab" * 16},
        "memory_mb": {"working_set_peak": 237.5, "phys_footprint_peak": 198},
        "frame_interval": {"count": 2, "p99_ms": 5},
        "present_return_interval": {"count": 2, "p99_ms": 5},
        "longest_present_intervals": [slow, other], "gpu_time": {"count": 0, "p99_ms": 0},
        "audio": {"underruns": 0, "max_callback_gap_ms": 3.1},
        "audio_latency": {"total_ms": {"n": 0, "p99_ms": 0}, "all_hits": {"mix_ms": {"n": 4, "p99_ms": 0.4}}},
    }
    return {"schema": 1, "session": {
        "app": {"git": "abc12345"}, "os": "macOS", "settings": {"frame_limit": "1000 fps", "skin": "private skin"},
        "window": {"width": 1920, "height": 1080, "mode": "Borderless"},
        "gfx": {"backend": "Metal", "present_mode": "Immediate", "adapter": "private adapter"},
        "audio": {"device": "private device"},
    }, "plays": [play], "in_progress": None}


class DiagSummary(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)

    def write(self, value, i=1):
        path = self.root / f"run-20261213-{i:06d}.json"
        path.write_text(json.dumps(value), encoding="utf8")
        return path

    def test_attribution_is_per_interval_and_sensitive_text_stays_local(self):
        a, b = diagnostic(), diagnostic()
        b["plays"][0]["frame_interval"]["p99_ms"] = 1
        result = ds.summarize([self.write(a), self.write(b, 2)])
        self.assertEqual(result["issues"], [])
        self.assertNotIn("private", json.dumps(result))
        group, = result["groups"]
        self.assertEqual(group["plays"], 2)
        self.assertEqual(group["metrics"]["frame_ms_p99"]["median"], 3)
        self.assertEqual(group["metrics"]["cpu_pct_one_core"]["median"], 55)
        self.assertEqual(group["metrics"]["phys_footprint_mb_peak"]["max"], 198)
        self.assertEqual(group["metrics"]["mix_all_hits_p99_ms"]["median"], 0.4)
        self.assertNotIn("keyed_hit_p99_ms", group["metrics"])
        self.assertNotIn("gpu_p99_ms", group["metrics"])
        self.assertEqual(group["metrics"]["audio_underruns"]["min"], 0)
        self.assertEqual(group["largest_component"], {"acquire_us": 2, "work_us": 2})
        self.assertEqual(group["worst"]["file_play"], [1, 1])
        self.assertEqual(group["worst"]["present_us"], 45)
        self.assertEqual(group["worst"]["gap_us"], 5000)

    def test_setup_separates_revisions_maps_scenarios_devices_and_rates(self):
        a = diagnostic()
        for obj, field, value in [("app", "git", "0000000000"), ("settings", "frame_limit", "Unlimited"),
                                  ("gfx", "present_mode", "FIFO"), ("audio", "device", "other"),
                                  ("map", "md5", "cd" * 16), ("window", "width", 1024),
                                  ("scenario", "start_at_ms", 0), ("play", "rate", 1.2), ("play", "mods", "HD")]:
            with self.subTest(field=field):
                b = diagnostic()
                p = b["plays"][0]
                (p if obj == "play" else (p[obj] if obj in ("map", "scenario") else b["session"][obj]))[field] = value
                self.assertEqual(len(ds.summarize([self.write(a), self.write(b, 2)])["groups"]), 2)

    def test_missing_identity_does_not_pool_plays(self):
        for field in ("git", "md5"):
            a = diagnostic()
            if field == "md5":
                a["plays"][0]["map"].pop(field)
            else:
                a["session"]["app"]["git"] = "unknown"
            a["plays"] *= 2
            groups = ds.summarize([self.write(a)])["groups"]
            self.assertEqual([g["setup"]["unmatched"] for g in groups], [[1, 1], [1, 2]])

    def test_older_logs_exclude_unavailable_measurements(self):
        d = diagnostic()
        p = d["plays"][0]
        del p["longest_present_intervals"], p["present_return_interval"]
        p.update(cpu_ms=0, memory_mb={"working_set_peak": 0.0, "private_peak": 0.0})
        group, = ds.summarize([self.write(d)])["groups"]
        for key in ("working_set_mb_peak", "private_mb_peak", "cpu_pct_one_core", "present_return_p99_ms"):
            self.assertNotIn(key, group["metrics"])
        self.assertIsNone(group["worst"])

    def test_corrupt_intervals_are_rejected(self):
        for field, value in [("sequence", 1), ("draws", -1), ("gap_us", True), ("acquire_us", 999999)]:
            d = diagnostic()
            d["plays"][0]["longest_present_intervals"][0][field] = value
            result = ds.summarize([self.write(d)])
            self.assertTrue(result["issues"])
            self.assertFalse(result["groups"])

    def test_bad_play_does_not_hide_a_valid_one(self):
        d = diagnostic()
        d["plays"].extend([None, {"frame_interval": {"count": 4, "p99_ms": 10 ** 500}},
                           dict(d["plays"][0], skin="unexpected"), dict(d["plays"][0], longest_present_intervals=[])])
        d["in_progress"] = {"frame_interval": {"count": 1, "p99_ms": 100}}
        result = ds.summarize([self.write(d)])
        self.assertEqual(len(result["issues"]), 5)
        self.assertEqual(result["groups"][0]["plays"], 1)

    def test_cli_deduplicates_overlaps_and_reports_missing_files(self):
        f = self.write(diagnostic())
        (self.root / "run-invalid.json").write_text("{}")
        cmd = [sys.executable, "-BI", ds.__file__, str(self.root), str(f)]
        full = subprocess.run(cmd, check=True, text=True, capture_output=True)
        self.assertIn("Worst gap 5000 us", full.stdout)
        self.assertNotIn("private", full.stdout)
        bad = self.write(float("nan"), 2)
        res = subprocess.run(cmd + ["--json", str(self.root / "private-name.json")], text=True, capture_output=True)
        self.assertEqual(res.returncode, 2)
        self.assertNotIn("private-name", res.stdout)
        report = json.loads(res.stdout)
        self.assertEqual(report["files"], 3)
        self.assertEqual(len(report["issues"]), 2)
        self.assertEqual(report["groups"][0]["plays"], 1)
        self.assertIn(bad, list(ds.sources([self.root])))


if __name__ == "__main__":
    unittest.main()
