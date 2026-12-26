"""Run anywhere with python -I -m unittest discover tools/bench -p test_paired_chart.py."""
import json
from pathlib import Path
import sys
import tempfile
import unittest
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[2]
DOCS = ROOT / "docs" / "bench"
sys.path[:0] = [str(ROOT / "tools" / name) for name in ("bench", "readme")]
import bench_chart
import bench_core
import export_uncapped
import paired_chart


class PublicPair(unittest.TestCase):
    def setUp(self):
        self.data = json.loads((DOCS / "windows-1000.json").read_bytes())
        self.uncapped = json.loads((DOCS / "windows-unlimited.json").read_bytes())

    def test_uncapped_charts_match_the_recordings_and_keep_the_capped_charts(self):
        with tempfile.TemporaryDirectory() as out:
            names = bench_chart.write_all(self.uncapped, out)
            capped = bench_chart.write_all(self.data, out)
            self.assertEqual(len(set(names + capped)), 8)
            for name in names:
                svg = (Path(out) / name).read_text(encoding="utf-8")
                self.assertEqual(svg, (DOCS / name).read_text(encoding="utf-8"))
                labels = list(ET.fromstring(svg).itertext())
                metrics = paired_chart.medians(self.uncapped)
                for key, label, _, fmt in paired_chart.UNLIMITED_ROWS:
                    self.assertIn(label, labels)
                    for value in metrics[key]:
                        self.assertIn(format(value, fmt), labels)
                for label in ("Both frame caps lifted", "Average FPS by round", "osu-pure", "osu!lazer", "Borderless"):
                    self.assertIn(label, svg)
                for row in self.uncapped["runs"]:
                    self.assertIn(format(row[2], ",.0f"), labels)

    def test_matched_uncapped_rejects_stock_cap_and_different_modes(self):
        for change in (dict(edition="practice"), dict(modes={"lazer": "flip", "osu-rs": "other"})):
            with self.assertRaises(ValueError):
                paired_chart.medians({**self.uncapped, **change})
        self.uncapped["runs"][0][2] = 1000
        self.uncapped["runs"][0][-1] = 60000
        with self.assertRaisesRegex(ValueError, "stock cap"):
            paired_chart.medians(self.uncapped)

    def test_uncapped_data_cannot_be_used_as_a_capped_pair_or_vice_versa(self):
        for data, scenario in ((self.uncapped, "exclusive-1000"), (self.data, "exclusive-unlimited")):
            with self.assertRaises(ValueError):
                paired_chart.medians({**data, "scenario": scenario})
        self.data["runs"][0][2] = 1011
        with self.assertRaises(ValueError):
            paired_chart.medians(self.data)

    def test_pure_playtest_charts(self):
        data = json.loads((DOCS / "pure-20261225.json").read_bytes())
        with tempfile.TemporaryDirectory() as out:
            names = bench_chart.write_all(data, out)
            self.assertEqual(len(names), 4)
            for name in names:
                svg = (Path(out) / name).read_text(encoding="utf-8")
                self.assertEqual(svg, (DOCS / name).read_text(encoding="utf-8"))
                labels = list(ET.fromstring(svg).itertext())
                for value in ("999.4", "44.4%", "274 MiB", "1.151", "1.343"):
                    self.assertIn(value, labels)
                self.assertNotIn("osu!lazer", svg)

    def test_bad_uncapped_frame_statistics_are_refused(self):
        first, *rest = self.uncapped["runs"]
        for column, value in (("frames_in_window", 120), ("low_1pct_fps", first[2] + 1),
                              ("frame_ms_max", 0.01), ("frame_ms_p99", float("nan"))):
            row = first.copy()
            row[self.uncapped["columns"].index(column)] = value
            with self.assertRaises(ValueError):
                paired_chart.medians({**self.uncapped, "runs": [row, *rest]})

    def test_all_published_charts_match_the_runs(self):
        with tempfile.TemporaryDirectory() as out:
            names = bench_chart.write_all(self.data, out)
            self.assertEqual(len(names), 4)
            for name in names:
                svg = (Path(out) / name).read_text(encoding="utf-8")
                self.assertEqual(svg, (DOCS / name).read_text(encoding="utf-8"))
                labels = list(ET.fromstring(svg).itertext())
                for value in ("0.72", "1.61", "1.13", "1.44", "1.38", "1.98",
                              "1.47", "2.41", "185.5", "886.8", "42.6", "168.3", "osu-pure", "1.50"):
                    self.assertIn(value, labels)
                self.assertNotIn("999.5 FPS", labels)
                self.assertNotIn("973.6 FPS", labels)
                self.assertNotIn("latency", svg.lower())
                self.assertNotIn("osu! stable", svg)

    def test_invalid_pairs_are_refused_before_writing(self):
        rows = self.data["runs"]
        for changes in ({"runs": rows[:-1]}, {"runs": rows[:1] + rows[:-1]}, {"sample": True},
                        {"runs": [rows[0][:-1] + [None]] + rows[1:]}):
            with tempfile.TemporaryDirectory() as out:
                with self.assertRaises(ValueError):
                    bench_chart.write_all({**self.data, **changes}, out)
                self.assertFalse(list(Path(out).iterdir()))

    def test_pure_exclusive_keeps_client_name_and_actual_modes(self):
        data = {**self.data, "scenario": "exclusive-1000",
                "modes": {"osu-rs": "Hardware: Legacy Flip", "lazer": "Composed: Flip"}}
        for layout in ("wide", "narrow"):
            svg = bench_chart.render(data, "dark", layout)
            self.assertIn("Exclusive fullscreen requested in both clients", svg)
            self.assertIn("osu-pure · Exclusive fullscreen", svg)
            self.assertIn("osu!lazer · Composited by Windows", svg)

    def test_borderless_needs_the_same_path(self):
        data = json.loads((DOCS / "windows-exclusive-1000.json").read_bytes())
        self.assertIn("Fullscreen requested", bench_chart.render(data, "dark", "wide"))
        data["scenario"] = "borderless-1000"
        with self.assertRaises(ValueError):
            bench_chart.render(data, "dark", "wide")
        self.assertIn("Borderless requested", bench_chart.render(self.data, "dark", "wide"))

    def test_export_uses_raw_runs_and_excludes_private_data(self):
        d = self.data
        sc = dict(id=d["scenario"], clients=list(d["modes"]), complete=True, rounds_requested=d["rounds"],
                  seconds=d["seconds"], map_search=d["map_search"], cap="1000", window_mode="borderless", runs=[])
        for rnd, client, fps, p99, p99_9, worst, p2d, mem, cpu in d["runs"]:
            mode = d["modes"][client]
            sc["runs"].append(dict(round=rnd, client=client, foreground_at_end=True, pid=42, measured_pid=42,
                                   resolution=dict(window=[1920, 1080], desktop=[1920, 1080]),
                                   setup=dict(refresh_hz=280, exe={"path": "private/osu-pure.exe" if client == "osu-rs" else "private/osu!.exe"}), present_mode=mode,
                                   present_modes_in_window={mode: 100}, frames_in_window=100, avg_fps=fps,
                                   present_interval_ms=dict(p99=p99, p99_9=p99_9, worst_0_1pct_mean=worst),
                                   present_to_display_ms=dict(p99=p2d),
                                   memory_cpu=dict(working_set_mb_avg=mem, cpu_percent_of_one_core_avg=cpu)))
        self.assertEqual(paired_chart.extract(sc, d["date"], d["source_sha256"]), d)
        for change in ({"foreground_at_end": False}, {"measured_pid": 23}, {"present_mode": "other"},
                       {"setup": {"refresh_hz": 60}}, {"start_crashes": [1]}):
            with self.assertRaises(ValueError):
                paired_chart.extract({**sc, "runs": sc["runs"][:-1] + [{**sc["runs"][-1], **change}]}, "", "")


class Capture(unittest.TestCase):
    def test_uncapped_export_checks_the_host_and_recording(self):
        run = dict(client="lazer", foreground_at_end=True, pid=5, measured_pid=5, present_buffer_size=16384,
                   setup=dict(cap_requested="unlimited", window_mode_requested="exclusive"),
                   resolution=dict(window=[1920, 1080], desktop=[1920, 1080]),
                   host_rates="unlimited=True draw=2147483647 update=2147483647",
                   presentmon_console="Started recording.\nStopped recording.")
        export_uncapped.check_run(run)
        for change in (dict(host_rates="unlimited=False draw=1000 update=1000"), dict(measured_pid=6),
                       dict(present_buffer_size=2048), dict(foreground_at_end=False),
                       dict(presentmon_console="1 ETW buffers were lost\nStopped recording.")):
            with self.assertRaises(ValueError):
                export_uncapped.check_run({**run, **change})

    def test_matched_capture_accepts_only_process_name_warning(self):
        run = dict(client="osu-rs", foreground_at_end=True, pid=5, measured_pid=5, present_buffer_size=16384,
                   setup=dict(cap_requested="unlimited", window_mode_requested="borderless", exe=dict(path="osu-pure.exe")),
                   notes=dict(backend_requested="dx12"), resolution=dict(window=[1920, 1080], desktop=[1920, 1080]),
                   presentmon_console=export_uncapped.NAME_WARNING + "\nStarted recording.\nStopped recording.")
        export_uncapped.check_run(run, matched=True)
        for extra in ("warning: unknown", "1 ETW buffers were lost"):
            with self.assertRaises(ValueError):
                export_uncapped.check_run({**run, "presentmon_console": run["presentmon_console"] + "\n" + extra}, matched=True)

    def test_only_one_source_and_mode_inside_measured_window(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / "test.csv"
            header = "CPUStartQPCTimeInMs,ProcessID,SwapChainAddress,PresentMode,MsBetweenPresents\n"
            base = "500,2,0x55,startup,1\n1100,1,0x12,flip,1\n"
            def capture(last):
                path.write_text(header + base + last)
                return bench_core.analyse_presents(path, 1, 2, expected_pid=1)
            self.assertEqual(capture("1200,1,0x12,flip,1")["frames_in_window"], 2)
            for row in ("1200,1,0x33,flip,1", "1200,2,0x12,flip,1", "1200,1,0x12,composed,1",
                        "1200,1,0x12,flip,nan", "1200,1,0x12,flip,NA"):
                with self.assertRaises(ValueError):
                    capture(row)
