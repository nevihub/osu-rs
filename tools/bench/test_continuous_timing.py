import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from continuous_timing import report, report_many


class ContinuousTiming(unittest.TestCase):
    def setUp(self):
        self.visual = dict(freq=10000, trace=[[0, 1000, 2, 100], [0, 1000, -2, 110],
                                             [0, 1000, -2, 120]])
        self.events = [[2, 4, 0], [101, 102, 2], [111, 112, -2], [121, 122, -2]]
        self.frames = [[2, 4, 5, 6, 7, 8, 9, 1, 0, 1],
                       [111, 112, 108, 113, 114, 115, 117, 1, 0, 3],
                       [121, 122, 123, 124, 125, 126, 127, 1, 0, 4]]

    def test_counts_every_input_in_a_shared_frame(self):
        data = report(self.visual, self.frames, self.events)[1000]
        self.assertEqual(data["total"]["n"], 3)
        self.assertEqual(data["latest"]["n"], 2)
        self.assertAlmostEqual(data["total"]["maximum"], 1.7)
        self.assertAlmostEqual(data["latest"]["maximum"], .7)
        self.assertEqual(data["gap"]["median"], 1)
        self.assertEqual(data["reports_per_second"], 1000)
        self.assertEqual(data["under_half_ms"], 0)
        self.assertAlmostEqual(data["dequeue_to_entry"]["median"], .1)
        self.assertNotIn("sweep_longest_near_lead_limit", data)

    def test_first_motion_includes_shared_frames_and_resets_per_block_and_trial(self):
        self.visual["trace"][-1][0] = 1
        trial = self.visual, self.frames, self.events, None
        data = report_many([trial, trial])[1000]
        self.assertEqual(data["total"]["n"], 6)
        self.assertEqual(data["first_motion"]["n"], 4)
        self.assertAlmostEqual(data["first_motion"]["median"], 1.2)
        self.assertEqual(data["first_motion_under_half_ms"], 0)
        # At the same repeat, a new report rate starts its own block.
        self.visual["trace"][1] = [0, 500, -2, 112]
        self.events[2][:2] = [112, 113]
        split = report_many([trial])
        self.assertEqual(split[500]["first_motion"]["p95"], .5)
        self.assertEqual(split[500]["first_motion_under_half_ms"], 0)
        self.assertEqual(split[1000]["first_motion"]["n"], 2)
        self.visual["trace"][1][-1] = 113
        self.events[2][:2] = [113, 114]
        self.assertEqual(report_many([trial])[500]["first_motion_under_half_ms"], 1)

    def test_resume_gap_needs_an_idle_frame_and_uses_present_timestamps(self):
        self.visual["trace"][-1][0] = 1
        stats = report(self.visual, self.frames, self.events)[1000]
        self.assertNotIn("resume_gap", stats)
        self.frames.insert(1, [0, 0, 97, 98, 98, 99, 100, 1, 0, 1])
        self.frames.insert(-1, [0, 0, 118, 119, 120, 121, 122, 1, 0, 3])
        stats = report(self.visual, self.frames, self.events)[1000]
        self.assertEqual(stats["resume_gap"]["n"], 2)
        self.assertAlmostEqual(stats["resume_gap"]["p01"], .5)
        self.assertAlmostEqual(stats["resume_gap"]["p99"], 1.7)
        self.assertAlmostEqual(stats["window_gap"]["p01"], .5)
        self.frames[1][7] = 0
        with self.assertRaisesRegex(ValueError, "before motion"):
            report(self.visual, self.frames, self.events)

    def test_prepared_image_time_and_overlap_with_each_report_are_separate(self):
        self.frames[1][3] = 108
        self.events[1][1] = 105
        # First image starts before both reports, only the first has to wait.
        # The final report arrives before ordinary acquisition even begins.
        self.visual["prepared"] = [[5, 6, 0, 5], [95, 104, 105, 108], [123, 124, 0, 123]]
        data = report(self.visual, self.frames, self.events)[1000]
        self.assertEqual(data["image_acquire"]["n"], 2)
        self.assertAlmostEqual(data["image_acquire"]["p99"], .9)
        self.assertEqual(data["image_acquire_over_half_ms"], 1)
        self.assertAlmostEqual(data["acquire"]["maximum"], .1)
        self.assertEqual(data["acquire_after_raw"]["n"], 3)
        self.assertAlmostEqual(data["acquire_after_raw"]["maximum"], .3)
        self.assertAlmostEqual(data["acquire_after_raw"]["median"], .1)
        self.assertAlmostEqual(data["wait_after_raw"]["maximum"], .1)
        self.assertEqual(data["wait_after_raw"]["median"], 0)

    def test_prepared_wait_counts_only_the_overlap_after_raw_arrival(self):
        self.frames[1][2] = 113
        self.visual["prepared"] = [[5, 6, 0, 5], [103, 110, 112, 113], [123, 124, 0, 123]]
        # The first move was drained before this acquisition, the second
        # arrived one tick before waking, and the last frame did not sleep.
        wait = report(self.visual, self.frames, self.events)[1000]["wait_after_raw"]
        self.assertEqual(wait["n"], 3)
        self.assertEqual(wait["median"], 0)
        self.assertAlmostEqual(wait["maximum"], .1)

    def test_rejects_partial_or_misaligned_preparation_records(self):
        original = self.visual, self.frames, self.events, None
        valid = [[5, 6, 0, 5], [108, 113, 0, 108], [123, 124, 0, 123]]
        timed = dict(self.visual, prepared=valid), self.frames, self.events, None
        with self.assertRaises(ValueError):
            report_many([original, timed])
        for last in ([], [[123, 124, 0, 124]], [[125, 124, 0, 123]], [[123, 125, 0, 123]]):
            with self.assertRaises(ValueError):
                report(dict(self.visual, prepared=valid[:-1] + last), self.frames, self.events)
        self.frames[-1][3] = 123
        for wake in (121, 124):
            with self.assertRaisesRegex(ValueError, "wake outside"):
                report(dict(self.visual, prepared=valid[:-1] + [[120, 122, wake, 123]]), self.frames, self.events)

    def test_replay_includes_empty_frames_and_resets_streak_on_new_sweep(self):
        # Four 0.5 ms gaps spend two periods of lead before the first move.
        frames = [[0, 0, t, t, t, t, t + 1, 1, 0, 1] for t in range(84, 104, 5)]
        frames += [[0, 0, t, t, t, t, t + 1, 1, 0, i] for i, t in enumerate([104, 114, 124], 2)]
        data = report(self.visual, frames, self.events, adaptive_wait=True)[1000]
        self.assertEqual(data["sweep_longest_near_lead_limit"], [3])
        self.visual["trace"][-1][0] = 1
        data = report(self.visual, frames, self.events, adaptive_wait=True)[1000]
        self.assertEqual(data["sweep_longest_near_lead_limit"], [2, 1])
        frames[-1][2:7] = [150, 150, 150, 150, 151]
        data = report(self.visual, frames, self.events, adaptive_wait=True)[1000]
        self.assertEqual(data["sweep_longest_near_lead_limit"], [2, 0])

    def test_overlapping_send_and_raw_wait_are_not_added(self):
        self.visual["calls"] = [[100, 104], [111, 113], [120, 120]]
        rows = [[90, 101, 102, 103], [106, 111, 112, 113], [121, 121, 122, 123]]
        data = report(self.visual, self.frames, self.events, rows)[1000]
        self.assertAlmostEqual(data["send_call"]["maximum"], .4)
        self.assertAlmostEqual(data["send_to_raw"]["maximum"], .1)
        self.assertEqual(data["send_to_raw_over_half_ms"], 0)
        self.assertAlmostEqual(data["raw_to_present"]["maximum"], 1.6)
        self.assertAlmostEqual(data["after_send"]["median"], 0)
        self.assertAlmostEqual(data["before_wait"]["maximum"], .1)
        self.assertAlmostEqual(data["send_to_present"]["maximum"], 1.7)
        self.assertAlmostEqual(data["dispatch"]["median"], .1)
        with self.assertRaises(ValueError):
            report(self.visual, self.frames, self.events, rows[:-1])
        with self.assertRaises(ValueError):
            report(self.visual, self.frames, self.events, rows + rows[:1])
        self.visual["calls"][0] = [102, 104]
        with self.assertRaises(ValueError):
            report(self.visual, self.frames, self.events, rows)

    def test_phase_times_use_ms_and_count_shared_frames_once(self):
        for frame in self.frames:
            frame.extend([1000, 2000, 3000, 55000, 21000, 7, 7])
        data = report(self.visual, self.frames, self.events)[1000]
        self.assertEqual(data["render"]["n"], 2)
        self.assertEqual(data["render_cpu_pairs"], [{"before": 7, "after": 7, "frames": 2}])
        self.frames[-1][-1] = 8
        pairs = report(self.visual, self.frames, self.events)[1000]["render_cpu_pairs"]
        self.assertEqual(pairs[-1], {"before": 7, "after": 8, "frames": 1})
        self.assertEqual(data["submit"]["n"], 2)
        self.assertAlmostEqual(data["submit"]["median"], .055)
        self.assertAlmostEqual(data["present"]["p95"], .021)
        self.frames[-1][13] = -1
        with self.assertRaises(ValueError):
            report(self.visual, self.frames, self.events)
        self.frames[-1].pop()
        with self.assertRaises(ValueError):
            report(self.visual, self.frames, self.events)

    def test_sweep_p95_keeps_each_block_separate(self):
        self.visual["trace"][-1][0] = 1
        values = report(self.visual, self.frames, self.events)[1000]["sweep_p95_ms"]
        self.assertEqual(len(values), 2)
        self.assertAlmostEqual(values[0], 1.7)
        self.assertAlmostEqual(values[1], .7)

    def test_sweep_threshold_is_strict(self):
        self.visual["trace"][-1][0] = 1
        self.frames[-1][:7] = [121, 122, 122, 123, 123, 123, 125]
        self.assertEqual(report(self.visual, self.frames, self.events)[1000]["sweeps_under_half_ms"], 0)
        self.frames[-1][6] = 124
        self.assertEqual(report(self.visual, self.frames, self.events)[1000]["sweeps_under_half_ms"], 1)

    def test_cpu_is_weighted_by_block_duration(self):
        self.visual["trace"][-1][0] = 1
        self.visual["usage"] = [[1000, .5, 1], [1000, 3, 3]]
        self.assertAlmostEqual(report(self.visual, self.frames, self.events)[1000]["process_cpu_cores"], .875)

    def test_pool_keeps_separate_clocks_sweeps_and_weighted_cpu(self):
        first = dict(self.visual, usage=[[1000, .5, 1.]])
        second = dict(self.visual, freq=20000, usage=[[1000, 3., 3.]])
        trials = [(v, self.frames, self.events, None) for v in (first, second)]
        stats = report_many(trials, adaptive_wait=True)[1000]
        self.assertEqual(stats["total"]["n"], 6)
        self.assertEqual(stats["window_gap"]["n"], 2)
        self.assertAlmostEqual(stats["window_presents_per_second"], 2000 / 1.5)
        self.assertEqual(stats["gaps_under_0_6_ms"], 1)
        self.assertEqual(stats["sweep_longest_near_lead_limit"], [0, 0])
        self.assertAlmostEqual(stats["sweep_p95_ms"][0], 1.7)
        self.assertAlmostEqual(stats["sweep_p95_ms"][1], .85)
        self.assertAlmostEqual(stats["process_cpu_cores"], .875)

    def test_pool_rejects_mixed_instrumentation_or_missing_samples(self):
        trial = self.visual, self.frames, self.events, None
        with self.assertRaises(ValueError):
            report_many([trial, (dict(self.visual, usage=[]), self.frames, self.events, None)])
        with self.assertRaises(ValueError):
            report_many([])
        with self.assertRaises(ValueError):
            report(self.visual, self.frames, [])

    def test_measurement_window_includes_rests_without_mixing_rates(self):
        self.visual["trace"][-1][0] = 1
        self.frames.insert(2, [0, 0, 118, 119, 119, 120, 121, 1, 0, 3])
        stats = report(self.visual, self.frames, self.events)[1000]
        self.assertNotIn("gap", stats)
        self.assertEqual(stats["window_gap"]["n"], 2)
        self.assertAlmostEqual(stats["window_gap"]["p99"], .6)
        self.visual["trace"][-1][1] = 500
        for stats in report(self.visual, self.frames, self.events).values():
            self.assertNotIn("window_gap", stats)

    def test_stop_stall_is_separate_from_sustained_gaps(self):
        self.frames.append([0, 0, 200, 201, 202, 203, 227, 1, 0, 4])
        data = report(self.visual, self.frames, self.events)[1000]
        self.assertEqual(data["stop_gap"]["maximum"], 10)
        self.assertEqual(data["gap"]["maximum"], 1)
        self.frames[-1][7] = 0
        with self.assertRaises(ValueError):
            report(self.visual, self.frames, self.events)

    def test_post_motion_intervals_stop_at_next_input_or_ten_frames(self):
        self.visual["trace"][-1][0] = 1
        self.frames.insert(2, [0, 0, 118, 119, 119, 120, 121, 1, 0, 3])
        self.frames.extend([[0, 0, t, t, t, t, t + 1, 1, 0, 4] for t in range(136, 247, 10)])
        data = report(self.visual, self.frames, self.events)[1000]
        self.assertEqual(data["post_motion_gap"]["n"], 11)
        self.assertEqual(data["post_motion_gap"]["p99"], 1)
        self.frames[-4][7] = 0
        with self.assertRaises(ValueError):
            report(self.visual, self.frames, self.events)

    def test_rejects_incomplete_or_invalid_cpu_samples(self):
        for usage in ([], [[500, .2, 1]], [[1000, .2, 0]], [[1000, float("nan"), 1]]):
            self.visual["usage"] = usage
            with self.assertRaises(ValueError):
                report(self.visual, self.frames, self.events)

    def test_includes_intermediate_presents_and_rejects_failed_ones(self):
        self.frames.insert(2, [0, 0, 118, 119, 119, 120, 121, 1, 0, 3])
        data = report(self.visual, self.frames, self.events)[1000]
        self.assertEqual(data["gap"]["n"], 2)
        self.assertAlmostEqual(data["gap"]["p01"], .4)
        self.assertAlmostEqual(data["gap"]["p99"], .6)
        self.frames[2][7] = 0
        with self.assertRaises(ValueError):
            report(self.visual, self.frames, self.events)

    def test_unmatched_reports_and_failed_presents_are_rejected(self):
        with self.assertRaises(ValueError):
            report(self.visual, self.frames, self.events[:-1])
        self.frames[1][7] = 0
        with self.assertRaises(ValueError):
            report(self.visual, self.frames, self.events)
