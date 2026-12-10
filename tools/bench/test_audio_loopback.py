"""Pure-part tests for audio_loopback.py (no game, no audio device): onset detector, percentiles,
frame/QPC mapping, planted-shift recovery, map builder. Run: python -m unittest tools/bench/test_audio_loopback.py
(from the repo root: python -m unittest discover -s tools/bench -p 'test_audio_loopback.py')."""
import os
import sys
import tempfile
import unittest
import zipfile

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import audio_loopback as A  # noqa: E402


class TestDetector(unittest.TestCase):
    rate = 48000

    def test_finds_bursts_at_right_frames(self):
        x = np.zeros(self.rate * 2)
        for at in (10000, 40000):
            x[at:at + 2000] = 0.5 * np.sin(np.arange(2000) * 0.05)
        onsets, det = A.find_onsets(x, self.rate)
        self.assertEqual(len(onsets), 2)
        self.assertLessEqual(abs(onsets[0] - 10000), 3)
        self.assertLessEqual(abs(onsets[1] - 40000), 3)
        self.assertEqual(det["baseline"], 0.0)

    def test_silence_has_no_onsets(self):
        onsets, _ = A.find_onsets(np.zeros(self.rate), self.rate)
        self.assertEqual(onsets, [])

    def test_quiet_bursts_below_hi_are_ignored(self):
        x = np.zeros(self.rate)
        x[10000:12000] = 1.0
        x[30000:32000] = 0.05 * np.sin(np.arange(2000) * 0.05)  # below 15% of peak
        onsets, _ = A.find_onsets(x, self.rate)
        self.assertEqual(len(onsets), 1)

    def test_planted_shift_moves_deltas_exactly(self):
        x = np.zeros(self.rate * 2)
        for at in (20000, 50000):
            x[at:at + 2000] = 0.5 * np.sin(np.arange(2000) * 0.05)
        q0 = A.qpc_now()
        anchors = [(0, q0), (48000, q0 + A.QPC_FREQ), (96000, q0 + 2 * A.QPC_FREQ)]
        presses = [int(round(A.frame_to_qpc(o - 4800, anchors))) for o in (20000, 50000)]
        res = A.planted_shift_check(x, self.rate, anchors, presses, shift_ms=10.0)
        self.assertTrue(res["ok"], res)
        self.assertEqual(res["n_compared"], 2)


class TestMapping(unittest.TestCase):
    def test_frame_qpc_roundtrip_and_single_anchor(self):
        q0 = 10_000_000_000
        anchors = [(0, q0), (4800, q0 + 1_000_000)]
        self.assertAlmostEqual(A.frame_to_qpc(2400, anchors), q0 + 500_000)
        self.assertAlmostEqual(A.qpc_to_frame(q0 + 500_000, anchors), 2400)
        one = [(100, q0)]
        self.assertAlmostEqual(A.frame_to_qpc(100 + 4800, one), q0 + A.QPC_FREQ // 10, delta=2)  # 4800 frames = 0.1 s
        self.assertAlmostEqual(A.qpc_to_frame(q0 + A.QPC_FREQ // 10, one), 100 + 4800, delta=2)

    def test_out_of_range_extrapolation(self):
        anchors = [(4800, 1_000_000), (9600, 2_000_000)]
        self.assertEqual(A.frame_to_qpc(0, anchors), 0)
        self.assertEqual(A.frame_to_qpc(14400, anchors), 3_000_000)


class TestPercentiles(unittest.TestCase):
    def test_nearest_rank(self):
        v = list(range(1, 101))
        self.assertEqual(A.nearest_rank(v, 50), 50)
        self.assertEqual(A.nearest_rank(v, 95), 95)
        self.assertEqual(A.nearest_rank(v, 99), 99)
        self.assertEqual(A.nearest_rank(v, 100), 100)
        self.assertEqual(A.nearest_rank([], 50), None)
        st = A.summary_stats([10.0, 20.0, 30.0, 40.0])
        self.assertEqual(st["n"], 4)
        self.assertEqual(st["p50_ms"], 20.0)


class TestMapBuilder(unittest.TestCase):
    def test_builds_os(self):
        A.set_max_presses(5)
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "t.osz")
            info = A.build_testmap(path)
            self.assertEqual(len(info["circles_ms"]), 5 + A.WARMUP_CIRCLES)
            self.assertEqual(info["counted_from_index"], A.WARMUP_CIRCLES)
            with zipfile.ZipFile(path) as z:
                names = z.namelist()
                osu = z.read("loopback-tier2.osu").decode()
            self.assertIn("audio.wav", names)
            self.assertIn("OverallDifficulty:0", osu)
            self.assertIn("CircleSize:0", osu)
            lines = [l for l in osu.splitlines() if ",1,0,0:0:0:0:" in l]
            self.assertEqual(len(lines), 5 + A.WARMUP_CIRCLES)
            positions = {tuple(l.split(",")[:2]) for l in lines}
            self.assertGreater(len(positions), 5)  # scattered: no stacking on one spot


if __name__ == "__main__":
    unittest.main()
