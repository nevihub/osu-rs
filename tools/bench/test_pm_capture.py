"""PresentMon capture validation without Windows, elevation or a running game."""
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pm_client  # noqa: E402


class CaptureIntegrity(unittest.TestCase):
    def test_buffer_for_high_frame_rates(self):
        for target in (("pid", 7), ("name", "osu!.exe")):
            args = pm_client.presentmon_args("session", "run.csv", target, 60)
            self.assertEqual(args[args.index("--set_circular_buffer_size") + 1], "16384")

    def test_lost_frames_in_otherwise_valid_output(self):
        for warning in ("warning: 211 overflowed present events detected.",
                        "warning: 1 ETW buffers were lost.", "warning: 52 ETW events were lost."):
            self.assertEqual(pm_client.capture_loss("started\n" + warning + "\nfinished"), warning)
        self.assertIsNone(pm_client.capture_loss("warning: 0 ETW buffers were lost."))
        self.assertIsNone(pm_client.capture_loss(" [PresentMon was stopped with Ctrl+Break]"))
        self.assertIsNone(pm_client.capture_loss(""))
