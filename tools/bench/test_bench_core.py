"""Unit tests of the pure benchmark code and of the chart. No game, no PresentMon, no window.
    python -m unittest discover tools/bench
"""
import csv
import json
import os
import sys
import tempfile
import unittest
import xml.etree.ElementTree as ET

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.path.insert(0, os.path.join(HERE, "..", "readme"))
import bench_core as core  # noqa: E402
import bench_chart  # noqa: E402

SAMPLE = os.path.join(HERE, "sample", "SAMPLE-bench-results.json")


class Order(unittest.TestCase):
    def test_rotates_each_round(self):
        o = core.round_orders(["osu-rs", "lazer", "stable"], 4)
        self.assertEqual(o[0], ["osu-rs", "lazer", "stable"])
        self.assertEqual(o[1], ["lazer", "stable", "osu-rs"])
        self.assertEqual(o[2], ["stable", "osu-rs", "lazer"])
        self.assertEqual(o[3], o[0])

    def test_balanced_positions(self):
        o = core.round_orders(["a", "b", "c"], 9)
        for c in "abc":
            self.assertEqual([r.index(c) for r in o].count(0), 3)


class Stats(unittest.TestCase):
    def test_spread(self):
        s = core.stats([1, 2, 3, 4, 5])
        self.assertEqual((s["n"], s["median"], s["min"], s["max"], s["p25"], s["p75"]), (5, 3, 1, 5, 2, 4))

    def test_empty_and_non_numbers(self):
        self.assertIsNone(core.stats([]))
        self.assertIsNone(core.stats([None, "x"]))


class Completeness(unittest.TestCase):
    def runs(self, client, n):
        return [{"client": client, "round": r} for r in range(1, n + 1)]

    def test_missing_round_makes_incomplete(self):
        runs = self.runs("a", 8) + self.runs("b", 5)
        fails = [{"client": "b", "round": 6, "reason": "lost the focus"}]
        ok, why = core.scenario_status(["a", "b"], 8, runs, fails, [])
        self.assertFalse(ok)
        self.assertIn("b: 5 of 8 rounds (lost the focus)", why)

    def test_complete(self):
        ok, why = core.scenario_status(["a", "b"], 8, self.runs("a", 8) + self.runs("b", 8), [], [])
        self.assertTrue(ok)
        self.assertEqual(why, [])

    def test_wrong_window_mode_makes_incomplete(self):
        ok, why = core.scenario_status(["a"], 2, self.runs("a", 2), [], [("a", "composed")])
        self.assertFalse(ok)

    def test_skipped_client_is_not_hidden_in_summary(self):
        sc = core.build_scenario("x", "play", ["a", "b"], 2, [], self.runs("a", 2), [{"client": "b", "round": 1, "reason": "skipped"}], {}, [])
        self.assertFalse(sc["complete"])
        self.assertNotIn("b", sc["summary"])
        self.assertIn("b: 0 of 2 rounds (skipped)", sc["incomplete_reasons"])


class WindowMode(unittest.TestCase):
    def test_exclusive_rejects_composed(self):
        self.assertFalse(core.check_window_mode("exclusive", "Composed: Flip", [1920, 1080], [1920, 1080])[0])
        self.assertTrue(core.check_window_mode("exclusive", "Hardware: Legacy Flip", [1920, 1080], [1920, 1080])[0])

    def test_borderless_needs_desktop_size(self):
        self.assertFalse(core.check_window_mode("borderless", "Composed: Flip", [1280, 720], [1920, 1080])[0])
        self.assertTrue(core.check_window_mode("borderless", "Composed: Flip", [1920, 1080], [1920, 1080])[0])


class Launch(unittest.TestCase):
    def test_first_of_three_lit_samples(self):
        s = [(0.0, 0.0), (0.05, 0.9), (0.10, 0.1), (0.15, 0.85), (0.20, 0.9), (0.25, 0.95), (0.30, 0.9)]
        self.assertEqual(core.first_stable_lit(s), 0.15)

    def test_never(self):
        self.assertIsNone(core.first_stable_lit([(0, 0.9), (1, 0.9)]))

    def test_lit_before_the_client_drew_does_not_count(self):
        lit = [(i * 0.05, 0.9) for i in range(10)]
        self.assertIsNone(core.first_stable_lit(lit))
        self.assertEqual(core.first_stable_lit(lit + [(0.5, 0.05), (0.55, 0.9), (0.6, 0.9), (0.65, 0.9)]), 0.55)


class Csv(unittest.TestCase):
    def write(self, rows):
        f = tempfile.NamedTemporaryFile("w", suffix=".csv", delete=False, newline="")
        w = csv.writer(f)
        w.writerow(["Application", "CPUStartQPCTimeInMs", "MsBetweenPresents", "MsBetweenDisplayChange", "MsUntilDisplayed", "PresentMode"])
        w.writerows(rows)
        f.close()
        self.addCleanup(os.unlink, f.name)
        return f.name

    def test_late_and_not_displayed(self):
        # 100 Hz: period 10 ms, late above 15 ms. Frame 3 is never displayed, frame 4 stays 30 ms.
        rows = [("g", 1000 + i * 10, 1.0 + i, d, u, "Composed: Flip")
                for i, (d, u) in enumerate([(10, 0.5), (10, 0.5), ("NA", "NA"), (30, 0.6), (10, 0.5)])]
        res = core.analyse_presents(self.write(rows), 0, 100, refresh_hz=100)
        self.assertEqual(res["not_displayed_frames"]["count"], 1)
        self.assertEqual(res["late_frames"]["count"], 1)
        self.assertEqual(res["present_mode"], "Composed: Flip")
        self.assertEqual(res["frames_in_window"], 5)
        self.assertIn("worst_0_1pct_mean", res["present_interval_ms"])

    def test_window_cut(self):
        rows = [("g", 1000 + i * 1000, 5.0, 10, 0.5, "x") for i in range(10)]  # one frame per second
        res = core.analyse_presents(self.write(rows), 3.0, 5.5, refresh_hz=100)
        self.assertEqual(res["frames_in_window"], 3)


class Chart(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        with open(SAMPLE, encoding="utf-8") as f:
            cls.results = json.load(f)

    def text(self, theme="light", layout="wide"):
        svg = bench_chart.render(self.results, theme, layout)
        root = ET.fromstring(svg)  # well-formed XML
        return svg, " ".join("".join(t.itertext()) for t in root.iter("{http://www.w3.org/2000/svg}text"))

    def test_sample_is_marked(self):
        self.assertTrue(self.results["sample"])
        self.assertIn("SAMPLE", os.path.basename(SAMPLE))
        for theme in ("light", "dark"):
            for layout in ("wide", "narrow"):
                _, txt = self.text(theme, layout)
                self.assertIn("(SAMPLE)", txt)
                self.assertIn("SAMPLE DATA", txt)

    def test_details_in_footer(self):
        _, txt = self.text()
        for needle in ("Run date 2000-01-01", "SAMPLE CPU", "SAMPLE GPU 0.0", "280 Hz", "1920x1080", "[exclusive-unlimited]",
                       "[borderless-unlimited]", "cap unlimited", "gaster blaster", "sha 0123456789", "skin argon", "SAMPLE asset sizes"):
            self.assertIn(needle, txt)

    def test_incomplete_is_stated(self):
        _, txt = self.text()
        self.assertIn("INCOMPLETE", txt)
        self.assertIn("stable: 5 of 8 rounds", txt)

    def test_not_measured_cells(self):
        _, txt = self.text()
        # stable and lazer have no audio latency and no click to photon; stable has no cold launch
        self.assertGreaterEqual(txt.count("not measured"), 5)

    def test_values_come_from_the_file(self):
        _, txt = self.text()
        for c, name in (("osu-rs", "osu-rs"),):
            st = self.results["scenarios"][0]["summary"][c]["frame_ms_p99"]
            self.assertIn(f"{st['median']:.2f} ms", txt)
        self.assertIn("111 MB", txt)   # install size input
        self.assertIn("170 MB", txt)   # lazer download size input

    def test_sample_refused_for_docs(self):
        docs = os.path.join(HERE, "..", "..", "docs", "bench")
        with self.assertRaises(SystemExit):
            sys.argv = ["bench_chart.py", SAMPLE]
            bench_chart.main()
        self.assertTrue(os.path.isdir(docs))

    def test_writes_four_files(self):
        with tempfile.TemporaryDirectory() as d:
            names = bench_chart.write_all(self.results, d)
            self.assertEqual(sorted(names), ["bench-dark-narrow.svg", "bench-dark.svg", "bench-light-narrow.svg", "bench-light.svg"])
            for n in names:
                ET.parse(os.path.join(d, n))

    def test_no_data_says_not_measured(self):
        empty = {"schema": 1, "date": "2000-01-01", "pc": {}, "scenarios": []}
        svg = bench_chart.render(empty, "dark", "narrow")
        ET.fromstring(svg)
        self.assertIn("not measured", svg)
        self.assertIn("No gameplay scenario", svg)


class Cli(unittest.TestCase):
    def test_parser_and_validation(self):
        import run_bench
        ap = run_bench.build_parser()
        a = ap.parse_args(["--scenario", "exclusive"])
        self.assertEqual(run_bench.scenario_id(a), "exclusive-unlimited")
        a.rounds = 3
        self.assertTrue(run_bench.validate(a))
        a.rounds = 8
        self.assertEqual(run_bench.validate(a), [])
        a = ap.parse_args(["--scenario", "launch", "--start", "cold"])
        self.assertTrue(any("--cold-cmd" in p for p in run_bench.validate(a)))


if __name__ == "__main__":
    unittest.main()
