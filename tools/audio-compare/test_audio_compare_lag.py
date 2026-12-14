"""Synthetic timing checks for audio_compare, using the same numpy/scipy dependencies."""
import json
from pathlib import Path
import sys
import tempfile
import unittest

import numpy as np
from scipy.io import wavfile

import audio_compare as ac

SR = ac.SR


class TestLag(unittest.TestCase):
    def test_common_shift_cancels(self):
        music = dict(offset_ms=0, corr=0.1, envelope_offset_ms=25, envelope_corr=0.91)
        hits = dict(matched=3, median_dt_ms=5)
        self.assertEqual(ac.relative_lag(music, hits, 0.75), dict(source="envelope", wall_ms=20, gameplay_ms=15))
        self.assertIsNone(ac.relative_lag(music, dict(matched=0), 0.75))
        music["envelope_corr"] = 0.1
        self.assertIsNone(ac.relative_lag(music, hits, 0.75))

    def test_wrong_platform_or_rate_requires_recapture(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / "cap.wav"
            wavfile.write(path, SR, np.zeros((SR, 2), dtype=np.float32))
            meta = dict(kind="osu-rs-audio-render", rate=0.75, start_frame=[0, SR], gameplay_ms=[0, 750],
                        platform_offset_ms=0 if sys.platform == "win32" else 15)
            path.with_suffix(".json").write_text(json.dumps(meta))
            with self.assertRaisesRegex(ValueError, "wrong capture rate"):
                ac.load_capture(path, expected_rate=1.5)
            with self.assertRaisesRegex(ValueError, "wrong platform offset"):
                ac.load_capture(path, expected_rate=0.75)

    def test_ht_clock_slope_interpolates_the_cut_frame(self):
        # Host steps of 1 ms (44.1 frames on average); at HT gameplay advances 0.75 ms per step from -1000 ms.
        # Gameplay 0 sits a third of the way through read 1333, at frame round(1333.33 * 44.1) = 58800.
        with tempfile.TemporaryDirectory() as d:
            n_reads = 6000
            sf = [int(round(i * SR / 1000.0)) for i in range(n_reads)]
            g = [-1000.0 + i * 0.75 for i in range(n_reads)]
            g[2000] = g[1999]  # a repeated clock value, as a clamped lead-in produces; deduped on load
            frames = int(sf[-1]) + SR
            data = np.zeros((frames, 2), dtype=np.float32)
            data[:, 0] = (np.arange(frames) / SR).astype(np.float32)
            data[:, 1] = data[:, 0]
            wav = Path(d) / "cap.wav"
            wavfile.write(wav, SR, data)
            wav.with_suffix(".json").write_text(json.dumps(dict(start_frame=sf, gameplay_ms=g)))
            seg, f0 = ac.cut(ac.load_capture(wav), 0.0, 1000.0)
            self.assertEqual(len(seg), int(round(1000.0 * SR / 1000.0)))
            self.assertAlmostEqual(f0, 58800, delta=1)
            self.assertAlmostEqual(float(seg[0, 0]) * SR, 58800, delta=1)

    def test_positive_means_b_later(self):
        rng = np.random.default_rng(3)
        a = rng.standard_normal(SR)
        b = np.zeros(SR)
        b[5000:] = a[:-5000]  # b is a delayed by 5000 samples
        lag, corr = ac.xcorr_lag(a, b, 300.0)
        self.assertAlmostEqual(lag, 5000 * 1000.0 / SR, delta=0.5)
        self.assertGreater(corr, 0.9)  # the zero-padded tail keeps it from 1.0
        lag2, _ = ac.xcorr_lag(b, a, 300.0)
        self.assertAlmostEqual(lag2, -5000 * 1000.0 / SR, delta=0.5)
