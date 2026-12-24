import sys
from pathlib import Path
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from cursor_timing import report


class CursorTiming(unittest.TestCase):
    def setUp(self):
        old = [0, 3, 381, 115, 0]
        new = [5, 10, 381, 0, 0]
        self.visual = dict(freq=10000, trace=[[0, -115, 100, old, [old, new]], [1, 115, 800, None, []]])
        self.frames = [[101, 103, 99, 102, 104, 105, 112, 1], [801, 802, 803, 804, 805, 806, 807, 1]]

    def test_slow_capture_is_separate_from_present(self):
        data = report(self.visual, self.frames)
        self.assertEqual(data["control"]["cpu_present_ms"]["maximum"], .7)
        row = data["capture"]["slowest_capture"]
        self.assertEqual(row["cpu_present_ms"], 1.2)
        self.assertEqual(row["capture_number"], 2)
        self.assertEqual(row["capture_duration_ms"], 5)
        self.assertEqual(row["capture_end_ms"], 10)

    def test_signed_offset_accounts_for_moves_dequeued_inside_frame(self):
        data = report(self.visual, self.frames)
        for group, offset in (("capture", -.4), ("control", .1)):
            row = data[group]["slowest_cpu_present"]
            self.assertEqual(row["dequeue_to_entry_ms"], offset)
            stages = ("injection_to_raw", "raw_to_dequeue", "dequeue_to_entry", "entry_to_acquire",
                      "acquire_to_drain", "drain_to_render", "render_to_return")
            self.assertAlmostEqual(sum(row[key + "_ms"] for key in stages), row["cpu_present_ms"])

    def test_optional_early_request_marker(self):
        extended = [row + [i + 1] for i, row in enumerate(self.frames)]
        self.assertEqual(report(self.visual, self.frames), report(self.visual, extended))
        extended[0][-1] = 3
        with self.assertRaises(ValueError):
            report(self.visual, extended)

    def test_reject_unobserved_or_ambiguous_steps(self):
        for frames in [self.frames[1:], self.frames * 2, [self.frames[0][:-1] + [0], self.frames[1]]]:
            with self.assertRaises(ValueError):
                report(self.visual, frames)
        self.visual["trace"][0][-1].pop()
        with self.assertRaises(ValueError):
            report(self.visual, self.frames)
