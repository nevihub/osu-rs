"""Unit tests of the Linux benchmark's pure parts with synthetic input. No game, no display, no /proc.
    python -I -m unittest discover tools/bench/linux -v
    (run from the repo root; -I keeps the repo root off sys.path so nothing local shadows the stdlib)
"""
import json
import os
from pathlib import Path
import tempfile
from unittest import mock
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(HERE))
import desktop_bench_core as core  # noqa: E402
import desktop_bench as drv  # noqa: E402  (imported for its parser/table only; nothing is launched)


def req(**kw):
    r = {"session": "auto", "backend": "vulkan", "display_mode": "borderless", "frame_limit": 1000,
         "size": None, "fullscreen_size": None, "map_words": "gaster blaster", "pick": 1,
         "seconds": 30, "start_at_ms": None, "mods": None, "skin": "argon"}
    r.update(kw)
    return r


def diag(**over):
    d = {"schema": 1,
         "session": {"app": {"name": "osu-rs", "version": "0-test"}, "os": "Linux",
                     "gfx": {"adapter": "Fake GPU", "backend": "Vulkan", "driver": "fake 1.0",
                             "present_mode": "Fifo", "frame_latency": 1},
                     "window": {"width": 1920, "height": 1080, "covers_monitor": True},
                     "settings": {"frame_limit": "1000 fps", "display_mode": "Borderless"}},
         "plays": [{"outcome": "quit",
                    "map": {"title": "Toby Fox - Megalovania", "difficulty": "Gaster Blaster", "set_id": 1049699, "md5": "a" * 32},
                    "frame_interval": {"count": 30000, "avg_ms": 1.0, "p50_ms": 1.0, "p95_ms": 1.2,
                                       "p99_ms": 1.8, "p99_9_ms": 4.2, "max_ms": 33.0},
                    "frame_work": {"count": 30000, "avg_ms": 0.4, "p99_ms": 0.9},
                    "memory_mb": {"working_set_peak": 512.0, "private_peak": 480.0},
                    "audio": {"underruns": 2, "max_callback_gap_ms": 21.5, "cpal_xruns": 0},
                    "wall_ms": 30000.0, "cpu_ms": 9000.0, "load": {}}],
         "in_progress": None, "events": []}
    d.update(over)
    return d


STDOUT = """\
startup: event loop resumed at 12 ms
adapter: Fake GPU (Vulkan), present mode: Some(Fifo), frame latency: 1
timing: first gameplay frame at 1800 ms of the run
--- run summary ---
frames drawn: 30001
clock at exit: 28956.0 ms (rate 1.00x, lead-in start -1044 ms)
frame time: average 1.001 ms (999 fps), worst 33.000 ms
audio: callbacks 3000, max callback gap 21.50 ms, buffer 960 frames, re-opened 0 times
audio: underruns 2 (source: late callbacks)
exit reason: --exit-after
"""


class RequestChecks(unittest.TestCase):
    def test_valid_request_passes(self):
        self.assertEqual(core.check_request(req()), [])

    def test_dx12_is_refused_on_linux(self):
        self.assertTrue(any("--backend" in e for e in core.check_request(req(backend="dx12"))))

    def test_bad_frame_limit_and_size(self):
        self.assertTrue(core.check_request(req(frame_limit=10)))
        self.assertTrue(core.check_request(req(frame_limit="fast")))
        self.assertTrue(core.check_request(req(size="800x600")))          # size needs windowed
        self.assertTrue(core.check_request(req(size="80x60", display_mode="windowed")))  # too small

    def test_seconds_floor_and_map_words(self):
        self.assertTrue(core.check_request(req(seconds=2)))
        self.assertTrue(core.check_request(req(map_words="  ")))


    def test_invalid_plan_is_refused_before_launch(self):
        for args in [dict(fullscreen_size="abc", display_mode="fullscreen"), dict(fullscreen_size="1280x720"),
                     dict(seconds=float("inf")), dict(map_words="song --list"), dict(map_md5="typo"),
                     dict(start_at_ms=float("nan"))]:
            with self.subTest(args=args):
                self.assertTrue(core.check_request(req(**args)))


class Builders(unittest.TestCase):
    def test_command_is_muted_autoplay_with_display_and_exit_after(self):
        cmd = core.build_command(req(), "/opt/osu-app")
        self.assertEqual(cmd[0], "/opt/osu-app")
        for flag in ("--auto", "--mute", "--skin", "argon", "--display", "borderless",
                     "--exit-after", "30", "--backend", "vulkan", "--pick", "1"):
            self.assertIn(flag, cmd)
        self.assertEqual(cmd[1:4], ["gaster", "blaster", "--pick"])

    def test_command_auto_backend_omits_backend_flag(self):
        self.assertNotIn("--backend", core.build_command(req(backend="auto"), "/x"))

    def test_settings_file_is_pinned_and_windowed_size(self):
        s = core.build_settings(req(size="1280x720", display_mode="windowed"))
        self.assertEqual(s["schema"], 2)
        self.assertEqual(s["windowed_size"], [1280, 720])
        self.assertEqual(s["frame_limit"], 1000)
        self.assertEqual(s["skin"], "argon")
        self.assertFalse(s["check_for_updates"])

    def test_pure_command_and_settings_follow_edition_rules(self):
        r = req(size="1280x720", display_mode="windowed")
        pure = core.build_command(r, "/opt/osu-pure")
        self.assertEqual(pure[0], "/opt/osu-pure")
        self.assertIn("--auto", pure)
        self.assertIn("--mute", pure)
        self.assertIn("--exit-after", pure)
        for flag in ("--pick", "--skin", "--display", "--backend", "--size"):
            self.assertNotIn(flag, pure)
        practice = core.build_command(r, "/opt/osu-app")
        for flag in ("--pick", "--skin", "--display"):
            self.assertIn(flag, practice)
        unlimited = core.build_command(req(frame_limit="unlimited"), "/opt/osu-pure")
        self.assertIn("--benchmark-uncapped", unlimited)
        self.assertNotIn("--benchmark-uncapped", core.build_command(req(), "/opt/osu-app"))
        parsed = drv.request_from_args(drv.build_parser().parse_args(
            ["--exe", "/opt/osu-pure", "--session", "x11", "--map-words", "gaster blaster"]))
        self.assertTrue(parsed["pure"])
        self.assertIn("osu-pure", " ".join(core.check_request(parsed)))
        parsed.update(display_mode="windowed", frame_limit=1000)
        self.assertIn("--pick 1", " ".join(core.check_request(dict(parsed, pick=2))))
        self.assertEqual(core.check_request(parsed), [])
        self.assertTrue(any("--start-at is unavailable" in e for e in core.check_request(req(pure=True, start_at_ms=5))))
        self.assertFalse(drv.request_from_args(drv.build_parser().parse_args(
            ["--exe", "/opt/osu-app", "--session", "x11", "--map-words", "gaster blaster"]))["pure"])

    def test_wayland_env(self):
        env, errs = core.build_env(req(session="wayland"), {"WAYLAND_DISPLAY": "wayland-1", "DISPLAY": ":0"}, "/d", "/s")
        self.assertEqual(errs, [])
        self.assertEqual(env["WAYLAND_DISPLAY"], "wayland-1")
        self.assertNotIn("DISPLAY", env)
        self.assertEqual(env["WGPU_BACKEND"], "vulkan")
        self.assertEqual((env["OSU_RS_SETTINGS"], env["OSU_RS_DIAG_DIR"]), ("/s", "/d"))

    def test_non_archive_env_isolates_appdata_and_seeds_pure_profile(self):
        with tempfile.TemporaryDirectory() as d:
            real = os.path.join(d, "real-user")
            os.makedirs(real)
            inherited = {"WAYLAND_DISPLAY": "wayland-1", "DISPLAY": ":0",
                         "HOME": real, "XDG_DATA_HOME": os.path.join(real, "data"),
                         "XDG_CACHE_HOME": os.path.join(real, "cache"), "XDG_CONFIG_HOME": os.path.join(real, "config"),
                         "APPDATA": os.path.join(real, "appdata"), "LOCALAPPDATA": os.path.join(real, "local"),
                         "OSU_RS_SETTINGS": os.path.join(real, "settings.json"),
                         "OSU_RS_SONGS": os.path.join(real, "songs"), "OSU_RS_ASSETS": os.path.join(real, "assets"),
                         "OSU_RS_NO_LAZER": "1", "OSU_RS_MEM_LOG": "1", "OSU_RENDER_BACKENDS": "none"}
            settings = os.path.join(d, "run01", "osu-rs-settings.json")
            env, errs = core.build_env(req(session="wayland"), inherited, os.path.join(d, "run01", "diag"), settings)
            self.assertEqual(errs, [])
            root = os.path.join(d, "run01")
            self.assertEqual(env["HOME"], os.path.join(root, "home"))
            self.assertEqual(env["XDG_DATA_HOME"], os.path.join(root, "home", "data"))
            self.assertEqual(env["XDG_CACHE_HOME"], os.path.join(root, "home", "cache"))
            self.assertEqual(env["XDG_CONFIG_HOME"], os.path.join(root, "home", "config"))
            for key in ("HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME", "XDG_CONFIG_HOME", "APPDATA", "LOCALAPPDATA"):
                self.assertNotEqual(env[key], inherited[key], key)
                self.assertEqual(os.path.commonpath([env[key], root]), root, key)
            for key in ("OSU_RS_SONGS", "OSU_RS_ASSETS", "OSU_RS_NO_LAZER", "OSU_RS_MEM_LOG", "OSU_RENDER_BACKENDS"):
                self.assertNotIn(key, env)
            config = {"schema": 2, "frame_limit": 1000, "skin": "argon"}
            core.shared.write_benchmark_settings(settings, config, env, platform="linux")
            pure = os.path.join(root, "home", "data", "osu-rs-pure", "settings.json")
            self.assertEqual(json.loads(Path(settings).read_text()), config)
            self.assertEqual(json.loads(Path(pure).read_text()), config)
            self.assertEqual(os.listdir(real), [], "the simulated real profile must stay untouched")

    def test_non_archive_run_keeps_readonly_lazer_data_reachable(self):
        script = """
import json, os, pathlib, sys
p = pathlib.Path
assert p(os.environ["XDG_DATA_HOME"], "osu", "marker.txt").read_text() == "real"
assert "OSU_RS_SONGS" not in os.environ and "OSU_RS_ASSETS" not in os.environ
assert "OSU_RENDER_BACKENDS" not in os.environ
assert json.loads(p(os.environ["XDG_DATA_HOME"], "osu-rs-pure", "settings.json").read_text())["frame_limit"] == 1000
(p(os.environ["OSU_RS_DIAG_DIR"]) / "run-20261213-010203.json").write_text(sys.argv[1])
print(sys.argv[2])
"""
        with tempfile.TemporaryDirectory() as tmp:
            real = os.path.join(tmp, "real-user")
            data = os.path.join(real, ".local", "share", "osu")
            os.makedirs(data)
            Path(data, "marker.txt").write_text("real")
            command = [sys.executable, "-I", "-c", script, json.dumps(diag()), STDOUT]
            inherited = {"HOME": real, "WAYLAND_DISPLAY": "wayland-1",
                         "OSU_RS_SONGS": os.path.join(real, "songs"), "OSU_RS_ASSETS": os.path.join(real, "assets"),
                         "OSU_RENDER_BACKENDS": "none"}
            with mock.patch.dict(os.environ, inherited), \
                    mock.patch.object(core, "build_command", return_value=command), \
                    mock.patch.object(drv, "log"):
                result = drv.run_one(req(session="wayland"), sys.executable, os.path.join(tmp, "out"), 1, 15)
            self.assertEqual(result["metrics"]["startup_ms"], 1800)
            self.assertEqual(Path(data, "marker.txt").read_text(), "real")
            self.assertFalse(Path(real, ".local", "share", "osu-rs-pure").exists())

    def test_wayland_without_display_fails(self):
        _env, errs = core.build_env(req(session="wayland"), {}, "/d", "/s")
        self.assertTrue(any("WAYLAND_DISPLAY" in e for e in errs))

    def test_x11_drops_wayland_display(self):
        env, errs = core.build_env(req(session="x11", backend="auto"),
                                   {"DISPLAY": ":0", "WAYLAND_DISPLAY": "wayland-1", "WAYLAND_SOCKET": "4", "WGPU_BACKEND": "gl"}, "/d", "/s")
        self.assertEqual(errs, [])
        self.assertNotIn("WAYLAND_DISPLAY", env)
        self.assertNotIn("WAYLAND_SOCKET", env)
        self.assertNotIn("WGPU_BACKEND", env)  # auto must not inherit a shell override

    def test_x11_without_display_fails(self):
        _env, errs = core.build_env(req(session="x11"), {}, "/d", "/s")
        self.assertTrue(any("DISPLAY" in e for e in errs))


class StdoutParsing(unittest.TestCase):
    def test_markers(self):
        m = core.parse_stdout(STDOUT)
        self.assertEqual(m["adapter"]["backend"], "Vulkan")
        self.assertEqual(m["first_gameplay_ms"], [1800.0])
        self.assertEqual(m["audio_underruns"], {"count": 2, "source": "late callbacks"})
        self.assertEqual(m["audio_callbacks"]["max_callback_gap_ms"], 21.5)
        self.assertEqual(m["frame_time"]["worst_ms"], 33.0)

    def test_pick_form_startup(self):
        m = core.parse_stdout("timing: first gameplay frame 2500.0 ms after the menu pick (at 4000 ms of the run)\n")
        self.assertEqual(core.startup_ms(None, m), 4000.0)


class DiagParsing(unittest.TestCase):
    def test_metrics_and_cpu(self):
        metrics, why = core.play_metrics(diag())
        self.assertIsNone(why)
        self.assertEqual(metrics["frame_interval"]["p99_ms"], 1.8)
        self.assertEqual(metrics["cpu_pct_one_core"], 30.0)
        self.assertEqual(metrics["gfx"]["backend"], "Vulkan")
        self.assertEqual(metrics["audio"]["underruns"], 2)

    def test_in_progress_only_is_a_failed_run(self):
        metrics, why = core.play_metrics(diag(plays=[], in_progress={"outcome": "playing"}))
        self.assertIsNone(metrics)
        self.assertIn("never finished", why)

    def test_no_plays_at_all(self):
        metrics, why = core.play_metrics(diag(plays=[], in_progress=None))
        self.assertIsNone(metrics)
        self.assertIn("no finished play", why)

    def test_newest_diag_name_wins(self):
        paths = ["/d/run-20261213-010203.json", "/d/run-20261213-020304.json", "/d/latest.json", "/d/other.txt"]
        self.assertEqual(core.newest_diag(paths), "/d/run-20261213-020304.json")
        self.assertIsNone(core.newest_diag(["/d/latest.json"]))


class Validation(unittest.TestCase):
    def metrics(self):
        m, _ = core.play_metrics(diag())
        return m

    def test_matching_run_passes(self):
        self.assertIsNone(core.validate_run(self.metrics(), core.parse_stdout(STDOUT), req()))

    def test_early_exit_wrong_chart_and_unconfirmed_settings_are_rejected(self):
        markers = core.parse_stdout(STDOUT)
        early = core.parse_stdout(STDOUT.replace("--exit-after", "window closed"))
        self.assertIn("ended early", core.validate_run(self.metrics(), early, req()))
        self.assertIn("map mismatch", core.validate_run(self.metrics(), markers, req(map_md5="b" * 32)))
        self.assertIsNone(core.validate_run(self.metrics(), markers, req(map_md5="A" * 32)))
        m = self.metrics()
        del m["settings"]["display_mode"]
        self.assertIn("display mode mismatch", core.validate_run(m, markers, req()))

    def test_backend_mismatch_fails(self):
        d = diag()
        d["session"]["gfx"]["backend"] = "Gl"
        m, _ = core.play_metrics(d)
        self.assertIn("backend mismatch", core.validate_run(m, core.parse_stdout(STDOUT), req()))

    def test_display_mode_mismatch_fails(self):
        d = diag()
        d["session"]["settings"]["display_mode"] = "Windowed"
        m, _ = core.play_metrics(d)
        self.assertIn("display mode mismatch", core.validate_run(m, {}, req()))

    def test_frame_limit_mismatch_fails(self):
        self.assertIn("frame limit mismatch", core.validate_run(self.metrics(), {}, req(frame_limit="unlimited")))

    def test_pure_frame_limit_labels_match_the_constrained_profile(self):
        d = diag()
        d["session"]["settings"]["frame_limit"] = "Basically unlimited"
        m, _ = core.play_metrics(d)
        markers = core.parse_stdout(STDOUT)
        self.assertIsNone(core.validate_run(m, markers, req(pure=True, frame_limit=1000)))
        self.assertIsNone(core.validate_run(m, markers, req(pure=True, frame_limit="unlimited")))
        self.assertIn("frame limit mismatch", core.validate_run(m, markers, req(pure=True, frame_limit=480)))
        self.assertIn("frame limit mismatch", core.validate_run(m, markers, req(frame_limit=1000)))

    def test_fullscreen_fallback_fails(self):
        m = core.parse_stdout("gfx: exclusive fullscreen failed (x); falling back to borderless\n")
        self.assertTrue(m["fell_back_to_borderless"])
        self.assertIn("fell back", core.validate_run(self.metrics(), m, req(display_mode="fullscreen",
                                                                           frame_limit=1000)))

    def test_startup_prefers_game_clock(self):
        self.assertEqual(core.startup_ms(self.metrics(), core.parse_stdout(STDOUT)), 1800.0)


class ProcParsing(unittest.TestCase):
    def test_statm(self):
        rss, priv = core.parse_statm("1000 250 50 10 0 0 0\n", 4096)
        self.assertEqual((rss, priv), (250 * 4096, 200 * 4096))
        self.assertIsNone(core.parse_statm("short\n"))

    def test_stat_cpu_with_spaces_in_comm(self):
        # fields after ')': state is [0], utime is 11, stime is 12
        after = ["R"] + ["0"] * 10 + ["150", "50"] + ["0"] * 30
        text = "1234 (osu-app (test)) " + " ".join(after) + "\n"
        self.assertEqual(core.parse_stat_cpu(text, 100), 2000.0)
        self.assertIsNone(core.parse_stat_cpu("1234 (x) R 0\n"))

    def test_io_read_bytes(self):
        self.assertEqual(core.parse_io_read_bytes("read_bytes: 12345\nwrite_bytes: 7\n"), 12345)
        self.assertIsNone(core.parse_io_read_bytes("write_bytes: 7\n"))

    def test_sample_summary(self):
        s = core.summarize_samples([(0.0, 100 * 1048576, 0.0), (10.0, 200 * 1048576, 5000.0)])
        self.assertEqual(s["rss_mb_peak"], 200.0)
        self.assertEqual(s["cpu_pct_one_core_avg"], 50.0)
        self.assertIn("too few", core.summarize_samples([(0.0, 1, 0.0)])["note"])


class Completeness(unittest.TestCase):
    def test_missing_run_is_incomplete_with_reason(self):
        runs = [{"run": 1, "metrics": {"frame_interval": {"p99_ms": 2.0}, "startup_ms": 1800.0}}]
        fails = [{"run": 2, "reason": "backend mismatch: requested vulkan, the game ran Gl"},
                 {"run": 3, "reason": "never finished"}]
        ok, reasons = core.scenario_status(3, runs, fails)
        self.assertFalse(ok)
        self.assertTrue(any("run 2" in r and "backend mismatch" in r for r in reasons))
        self.assertTrue(any("run 3" in r for r in reasons))

    def test_complete_when_all_runs_present(self):
        runs = [{"run": i, "metrics": {"frame_interval": {"p99_ms": float(i)}}} for i in (1, 2, 3)]
        ok, reasons = core.scenario_status(3, runs, [])
        self.assertTrue(ok)
        self.assertEqual(reasons, [])

    def test_summary_median_and_spread(self):
        runs = [{"run": i, "metrics": {"frame_interval": {"p99_ms": v}, "startup_ms": 1000.0 * i}}
                for i, v in enumerate([2.0, 4.0, 16.0], start=1)]
        s = core.summarize_runs(runs)
        self.assertEqual(s["frame_ms_p99"]["median"], 4.0)
        self.assertEqual(s["frame_ms_p99"]["max"], 16.0)
        self.assertIsNone(s["audio_underruns"])


class DriverSurface(unittest.TestCase):
    def test_parser_defaults_match_the_windows_preset(self):
        a = drv.build_parser().parse_args([])
        r = drv.request_from_args(a)
        self.assertEqual(core.check_request(r), [])
        self.assertEqual((r["backend"], r["display_mode"], r["frame_limit"], r["map_words"]),
                         ("vulkan", "borderless", 1000, "gaster blaster"))

    def test_runner_reads_a_fresh_diagnostic_file_and_waits_for_stdout(self):
        # Simulate the executable boundary with a child using the Python stdlib only.
        script = """
import json, os, pathlib, sys
settings = json.loads(pathlib.Path(os.environ["OSU_RS_SETTINGS"]).read_text())
assert settings["frame_limit"] == 1000
out = pathlib.Path(os.environ["OSU_RS_DIAG_DIR"])
(out / "run-20261213-010203.json").write_text(sys.argv[1])
print(sys.argv[2])
"""
        with tempfile.TemporaryDirectory() as out:
            command = [sys.executable, "-I", "-c", script, json.dumps(diag()), STDOUT]
            with mock.patch.object(core, "build_command", return_value=command), mock.patch.object(drv, "log"):
                result = drv.run_one(req(), sys.executable, out, 1, startup_timeout=15)
            self.assertEqual(result["metrics"]["startup_ms"], 1800)
            self.assertEqual(result["metrics"]["frame_interval"]["p99_ms"], 1.8)
            self.assertIn("exit reason", (Path(out) / "run01/stdout.txt").read_text())
            pure = Path(out) / "run01" / "home" / "data" / "osu-rs-pure" / "settings.json"
            self.assertEqual(json.loads(pure.read_text())["frame_limit"], 1000)
            with self.assertRaises(SystemExit):
                drv.resolve_out(out)
            with self.assertRaises(FileExistsError):
                drv.run_one(req(), sys.executable, out, 1, startup_timeout=15)

    def test_out_inside_repo_is_refused(self):
        with self.assertRaises(SystemExit):
            drv.resolve_out(os.path.join(drv.REPO, "bench-out"))

    def test_table_shows_missing_metrics_as_na_not_zero(self):
        text = drv.table({"frame_ms_p99": core.stats([1.8, 2.0])})
        self.assertIn("frame interval p99", text)
        self.assertIn("n/a", text)


if __name__ == "__main__":
    unittest.main()
