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


class IsolatedSettings(unittest.TestCase):
    """Pure ignores OSU_RS_SETTINGS, so benchmarks must redirect app-data roots and seed both editions' files."""

    def test_each_platforms_pure_profile_is_seeded_under_isolated_appdata(self):
        cases = [
            ("windows", ("appdata", "roaming", "osu-rs-pure", "settings.json")),
            ("linux", ("home", "data", "osu-rs-pure", "settings.json")),
            ("macos", ("home", "Library", "Application Support", "osu-rs-pure", "settings.json")),
        ]
        for platform, pure_rel in cases:
            with self.subTest(platform=platform), tempfile.TemporaryDirectory() as d:
                real = os.path.join(d, "real-user")
                os.makedirs(real)
                inherited = {
                    "HOME": os.path.join(real, "home"),
                    "APPDATA": os.path.join(real, "appdata"),
                    "LOCALAPPDATA": os.path.join(real, "localappdata"),
                    "XDG_DATA_HOME": os.path.join(real, "data"),
                    "XDG_CACHE_HOME": os.path.join(real, "cache"),
                    "XDG_CONFIG_HOME": os.path.join(real, "config"),
                    "OSU_RS_SETTINGS": os.path.join(real, "settings.json"),
                }
                env = dict(inherited)
                root = os.path.join(d, "run-env")
                settings = os.path.join(d, "run", "osu-rs-settings.json")
                config = {"schema": 2, "frame_limit": 1000, "skin": "argon"}
                core.isolate_app_data(env, root, platform=platform)
                written = core.write_benchmark_settings(settings, config, env, platform=platform)
                self.assertIn(os.path.abspath(settings), written)
                pure = os.path.join(root, *pure_rel)
                written_abs = [os.path.abspath(p) for p in written]
                self.assertIn(os.path.abspath(pure), written_abs)
                normal = os.path.join(os.path.dirname(os.path.dirname(pure)), "osu-rs", "settings.json")
                self.assertIn(os.path.abspath(normal), written_abs)
                for key in ("HOME", "APPDATA", "LOCALAPPDATA", "XDG_DATA_HOME", "XDG_CACHE_HOME", "XDG_CONFIG_HOME"):
                    self.assertNotEqual(env[key], inherited[key], key)
                    self.assertEqual(os.path.commonpath([env[key], root]), root, key)
                for path in written:
                    with open(path, encoding="utf-8") as f:
                        self.assertEqual(json.load(f), config)
                self.assertEqual(os.listdir(real), [], "the simulated real profile must stay untouched")

    def test_refuses_to_seed_settings_without_isolated_roots(self):
        with tempfile.TemporaryDirectory() as d:
            settings = os.path.join(d, "osu-rs-settings.json")
            with self.assertRaises(ValueError):
                core.write_benchmark_settings(settings, {"schema": 2}, {}, platform="windows")
            with self.assertRaises(ValueError):
                core.write_benchmark_settings(settings, {"schema": 2}, {"HOME": ""}, platform="linux")
            with self.assertRaises(ValueError):
                core.write_benchmark_settings(settings, {"schema": 2}, {}, platform="macos")
            self.assertFalse(os.path.exists(settings))

    def test_settings_paths_match_rust_platform_precedence(self):
        # Rust paths.rs: Windows APPDATA; macOS HOME/Library/Application Support; Linux XDG_DATA_HOME
        # only when non-empty, else HOME/.local/share. Practice uses OSU_RS_SETTINGS; Pure uses this path.
        win = core.app_data_settings_paths({"APPDATA": "/a", "HOME": "/h", "XDG_DATA_HOME": "/x"}, platform="win32")
        self.assertEqual(win["osu-rs-pure"], core.Path("/a/osu-rs-pure/settings.json"))
        mac = core.app_data_settings_paths({"HOME": "/h", "XDG_DATA_HOME": "/x"}, platform="darwin")
        self.assertEqual(mac["osu-rs"], core.Path("/h/Library/Application Support/osu-rs/settings.json"))
        self.assertEqual(mac["osu-rs-pure"], core.Path("/h/Library/Application Support/osu-rs-pure/settings.json"))
        xdg = core.app_data_settings_paths({"HOME": "/h", "XDG_DATA_HOME": "/x"}, platform="linux")
        self.assertEqual(xdg["osu-rs-pure"], core.Path("/x/osu-rs-pure/settings.json"))
        for value in (None, ""):
            env = {"HOME": "/h"}
            if value is not None:
                env["XDG_DATA_HOME"] = value
            fallback = core.app_data_settings_paths(env, platform="linux")
            self.assertEqual(fallback["osu-rs"], core.Path("/h/.local/share/osu-rs/settings.json"))

    def test_strip_private_env_removes_inherited_overrides(self):
        env = {"PATH": "/bin", "OSU_RS_SONGS": "/real/songs", "OSU_RS_SETTINGS": "/real/s.json",
               "OSU_RS_NO_LAZER": "1", "OSU_RENDER_BACKENDS": "vulkan", "OSU_RENDER_ADAPTER": "x",
               "WGPU_BACKEND": "dx12"}
        self.assertEqual(core.strip_private_env(env, ("OSU_RS_", "OSU_RENDER_")), {"PATH": "/bin", "WGPU_BACKEND": "dx12"})
        self.assertEqual(core.strip_private_env(env), {"PATH": "/bin"})
        for name in ("osu-pure", "osu-pure.exe", "OSU-PURE.EXE", "/x/osu-pure.app"):
            self.assertTrue(core.is_pure_binary(name), name)
        for name in ("osu-pure-helper.exe", "osu-rs.exe", "osu-app", "not-it"):
            self.assertFalse(core.is_pure_binary(name), name)

    def test_readonly_lazer_is_preserved_under_isolated_roots_on_each_platform(self):
        def tree(root):
            return sorted(os.path.relpath(os.path.join(base, name), root)
                          for base, dirs, files in os.walk(root) for name in dirs + files)

        cases = ("windows", "linux", "macos")
        for platform in cases:
            with self.subTest(platform=platform), tempfile.TemporaryDirectory() as d:
                real = os.path.join(d, "real-user")
                if platform == "windows":
                    base = {"APPDATA": os.path.join(real, "appdata"),
                            "LOCALAPPDATA": os.path.join(real, "local")}
                    targets = {
                        "data": os.path.join(base["APPDATA"], "osu"),
                        "install": os.path.join(base["LOCALAPPDATA"], "osulazer"),
                        "assets": os.path.join(base["LOCALAPPDATA"], "osu-rs", "lazer-resources", "lazer"),
                    }
                elif platform == "macos":
                    base = {"HOME": real}
                    targets = {
                        "data": os.path.join(real, "Library", "Application Support", "osu"),
                        "app": os.path.join(real, "Applications", "osu!.app"),
                        "install": os.path.join(real, ".local", "share", "osulazer"),
                        "assets": os.path.join(real, ".local", "share", "osu-rs", "lazer-resources", "lazer"),
                    }
                else:
                    base = {"HOME": real}
                    targets = {
                        "data": os.path.join(real, ".local", "share", "osu"),
                        "install": os.path.join(real, ".local", "share", "osulazer"),
                        "assets": os.path.join(real, ".local", "share", "osu-rs", "lazer-resources", "lazer"),
                    }
                for path in targets.values():
                    os.makedirs(path)
                    with open(os.path.join(path, "marker.txt"), "w", encoding="utf-8") as f:
                        f.write("read only")
                before = tree(real)
                env = dict(base)
                root = os.path.join(d, "run-env")
                core.isolate_app_data(env, root, platform=platform)
                added = core.preserve_lazer_readonly(env, base, platform=platform)
                self.assertIn("lazer_data", added)
                self.assertIn("lazer_install", added)
                self.assertIn("lazer_assets", added)
                data = added["lazer_data"]
                self.assertTrue(os.path.samefile(data, targets["data"]))
                self.assertTrue(os.path.samefile(os.path.join(env["OSU_RS_ASSETS"]), targets["assets"]))
                self.assertEqual(os.path.commonpath([data, root]), root)
                if platform == "macos":
                    self.assertTrue(os.path.samefile(added["lazer_app"], targets["app"]))
                config = {"schema": 2, "skin": "argon"}
                written = core.write_benchmark_settings(os.path.join(root, "run", "settings.json"), config, env, platform=platform)
                self.assertTrue(all(os.path.commonpath([os.path.abspath(p), root]) == root for p in written))
                self.assertEqual(tree(real), before, "the real lazer folders must stay untouched")
                hidden_env = dict(base)
                core.isolate_app_data(hidden_env, os.path.join(d, "hidden"), platform=platform)
                hidden_env["OSU_RS_NO_LAZER"] = "1"
                self.assertEqual(core.preserve_lazer_readonly(hidden_env, base, platform=platform), {})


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


class Fullscreen1000(unittest.TestCase):
    def test_paired_settings(self):
        rs = core.fullscreen_1000_settings("osu-rs")
        self.assertEqual(rs["frame_limit"], 1000)
        self.assertEqual(rs["size_fullscreen"], [1920, 1080])
        self.assertEqual(rs["display_mode"], "fullscreen")
        self.assertEqual(core.fullscreen_1000_settings("lazer"), {
            "SizeFullscreen": "1920x1080", "WindowMode": "Fullscreen",
            "FrameSync": "Unlimited", "VolumeUniversal": "0"})
        with self.assertRaises(ValueError):
            core.fullscreen_1000_settings("stable")

    def test_borderless_requires_the_same_presentation_path(self):
        rs = core.fullscreen_1000_settings("osu-rs", "borderless")
        lazer = core.fullscreen_1000_settings("lazer", "borderless")
        self.assertEqual((rs["display_mode"], rs["frame_limit"]), ("borderless", 1000))
        self.assertEqual((lazer["WindowMode"], lazer["VolumeUniversal"]), ("Borderless", "0"))
        runs = [dict(client=c, setup=dict(map_search="gaster blaster"), present_mode="Composed: Flip")
                for c in ["osu-rs", "lazer"]]
        self.assertFalse(core.paired_mode_problems(runs, "borderless"))
        runs[0]["present_mode"] = "Hardware: Legacy Flip"
        self.assertTrue(core.paired_mode_problems(runs, "borderless"))
        self.assertFalse(core.paired_mode_problems(runs, "exclusive"))
        runs.append(dict(runs[0], present_mode="Composed: Flip"))
        self.assertTrue(core.paired_mode_problems(runs, "exclusive"))

    def test_rejects_focus_loss_wrong_or_missing_size_and_refresh_changes(self):
        size = (1920, 1080)
        self.assertIsNone(core.fullscreen_1000_error(size, list(size), True, 144, 144))
        for args in [(None, size, True, 60, 60), (size, size, False, 60, 60),
                     ((1280, 720), size, True, 60, 60), (size, (3840, 2160), True, 60, 60),
                     (size, size, True, 60, 120), (size, size, True, 1, 1)]:
            with self.subTest(args=args):
                self.assertTrue(core.fullscreen_1000_error(*args))


class WindowMode(unittest.TestCase):
    def test_exclusive_rejects_composed(self):
        self.assertFalse(core.check_window_mode("exclusive", "Composed: Flip", [1920, 1080], [1920, 1080])[0])
        self.assertTrue(core.check_window_mode("exclusive", "Hardware: Legacy Flip", [1920, 1080], [1920, 1080])[0])

    def test_borderless_needs_desktop_size(self):
        self.assertFalse(core.check_window_mode("borderless", "Composed: Flip", [1280, 720], [1920, 1080])[0])
        self.assertTrue(core.check_window_mode("borderless", "Composed: Flip", [1920, 1080], [1920, 1080])[0])


class ResultsMerge(unittest.TestCase):
    """The 2026-12-11 stale date: a file finished 2026-12-11 printed 'Run date 2026-12-08' because the merge kept the
    old top-level date. The date now comes from the scenarios in the merged file."""

    def fresh(self, date, sc_id="exclusive-unlimited", finished=None):
        return {"schema": 1, "date": date, "finished": finished or f"{date}T01:00:00", "scenarios": [{"id": sc_id}]}

    def test_replacing_the_only_scenario_takes_the_new_date(self):
        old = self.fresh("2026-12-08")
        merged = core.merge_results(old, self.fresh("2026-12-11"))
        self.assertEqual(merged["date"], "2026-12-11")
        self.assertEqual(merged["finished"], "2026-12-11T01:00:00")
        self.assertEqual([s["id"] for s in merged["scenarios"]], ["exclusive-unlimited"])
        self.assertEqual(merged["scenarios"][0]["date"], "2026-12-11")

    def test_kept_legacy_scenarios_span_to_the_old_date(self):
        old = {"date": "2026-12-08", "finished": "2026-12-08T02:00:00",
               "scenarios": [{"id": "exclusive-unlimited"}, {"id": "borderless-unlimited"}]}
        merged = core.merge_results(old, self.fresh("2026-12-11"))
        self.assertEqual(merged["date"], "2026-12-08 to 2026-12-11")
        self.assertEqual([s["id"] for s in merged["scenarios"]], ["borderless-unlimited", "exclusive-unlimited"])

    def test_same_day_merge_stays_one_date_and_no_old_file_works(self):
        merged = core.merge_results(self.fresh("2026-12-11", "a"), self.fresh("2026-12-11", "b"))
        self.assertEqual(merged["date"], "2026-12-11")
        self.assertEqual(core.merge_results(None, self.fresh("2026-12-11"))["date"], "2026-12-11")

    def test_scenario_own_dates_span(self):
        old = {"date": "2026-12-08", "scenarios": [{"id": "a", "date": "2026-12-10"}]}
        merged = core.merge_results(old, self.fresh("2026-12-11", "b"))
        self.assertEqual(merged["date"], "2026-12-10 to 2026-12-11")


class LazerExclusive(unittest.TestCase):
    def test_lazer_composed_is_the_known_limitation_note(self):
        ok, note = core.check_window_mode("exclusive", "Composed: Flip", [1920, 1080], [1920, 1080], client="lazer")
        self.assertFalse(ok)
        self.assertTrue(core.is_no_exclusive_note(note))
        self.assertIn("no exclusive mode on this renderer", note)

    def test_other_clients_composed_is_still_a_failure(self):
        ok, note = core.check_window_mode("exclusive", "Composed: Flip", [1920, 1080], [1920, 1080], client="osu-rs")
        self.assertFalse(ok)
        self.assertFalse(core.is_no_exclusive_note(note))

    def test_lazer_non_composed_passes(self):
        self.assertTrue(core.check_window_mode("exclusive", "Hardware: Legacy Flip", [1920, 1080], [1920, 1080], client="lazer")[0])


class LaunchDiagnosisText(unittest.TestCase):
    def state(self, **kw):
        s = {"foreground_pid": 999, "foreground_exe": "explorer.exe", "foreground_title": "Desktop",
             "foreground_rect": [0, 0, 1920, 1080], "desktop": [1920, 1080], "client_pids": [4242], "windows": []}
        s.update(kw)
        return s

    def test_no_window(self):
        self.assertIn("no client window yet", core.launch_diagnosis(self.state()))

    def test_window_but_not_foreground(self):
        txt = core.launch_diagnosis(self.state(windows=[{"pid": 4242, "title": "osu!", "size": [1920, 1080]}]))
        self.assertIn("not foreground", txt)
        self.assertIn("explorer.exe", txt)

    def test_foreground_but_too_small(self):
        txt = core.launch_diagnosis(self.state(foreground_pid=4242, foreground_exe="osu!.exe",
                                               windows=[{"pid": 4242, "title": "osu!", "size": [1366, 768]}]))
        self.assertIn("no client window covers the desktop", txt)

    def test_covering_and_foreground(self):
        txt = core.launch_diagnosis(self.state(foreground_pid=4242,
                                               windows=[{"pid": 4242, "title": "osu!", "size": [1920, 1080]}]))
        self.assertIn("covers the desktop and is foreground", txt)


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

    def test_slowest_percent_rounds_up_and_averages_frame_gaps(self):
        # 101 samples include two frames in the slowest 1%, not just the max.
        rows = [("g", i * 10, v, 10, 0, "flip") for i, v in enumerate([1.0] * 99 + [3.0, 5.0])]
        interval = core.analyse_presents(self.write(rows), 0, 2)["present_interval_ms"]
        self.assertEqual(interval["worst_1pct_mean"], 4.0)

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

    def test_run_date_spans_scenario_dates(self):
        results = {"schema": 1, "date": "2026-12-08", "pc": {}, "scenarios": [
            {"id": "a", "date": "2026-12-10"}, {"id": "b", "date": "2026-12-11"}]}
        self.assertEqual(bench_chart.run_date(results), "2026-12-10 to 2026-12-11")
        self.assertEqual(bench_chart.run_date({"date": "2026-12-08", "scenarios": [{"id": "a"}]}), "2026-12-08")

    def test_no_exclusive_mode_is_a_caveat_not_incomplete(self):
        note = "lazer: no exclusive mode on this renderer (asked for exclusive fullscreen but PresentMon saw 'Composed: Flip')"
        sc = {"id": "exclusive-unlimited", "kind": "play", "window_mode": "exclusive", "cap": "unlimited",
              "map_search": "gaster blaster", "seconds": 60, "settle_seconds": 5, "clients": ["lazer"],
              "rounds_requested": 9, "runs": [], "complete": True, "incomplete_reasons": [],
              "window_mode_notes": [note], "setup": {}, "summary": {}}
        svg = bench_chart.render({"schema": 1, "date": "2026-12-11", "pc": {}, "scenarios": [sc]}, "light", "wide")
        ET.fromstring(svg)
        txt = " ".join("".join(t.itertext()) for t in ET.fromstring(svg).iter("{http://www.w3.org/2000/svg}text"))
        self.assertIn("no exclusive mode on this renderer", txt)
        self.assertNotIn("INCOMPLETE", txt)

    def test_no_data_says_not_measured(self):
        empty = {"schema": 1, "date": "2000-01-01", "pc": {}, "scenarios": []}
        svg = bench_chart.render(empty, "dark", "narrow")
        ET.fromstring(svg)
        self.assertIn("not measured", svg)
        self.assertIn("No gameplay scenario", svg)


class Cli(unittest.TestCase):
    @unittest.skipUnless(sys.platform == "win32", "run_bench is Windows-only")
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
