"""Tests for the per-block `// lazer:` counting in bloat_budget.py. Run: python3 -I tools/check/test_bloat_budget.py"""
import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from bloat_budget import (
    WINDOWS_TARGET,
    classify_counts,
    count_duplicated,
    hidden_lazer_doc_lines,
    measure_deps,
    measure_exe,
    measure_verdict,
    parse_host_triple,
)


class ClassifyCounts(unittest.TestCase):
    def test_doc_marker_marks_only_the_item_below_it(self):
        text = (
            "//! own module doc\n"
            "\n"
            "/// lazer: Foo.bar\n"
            "pub fn bar() {\n"
            "    1\n"
            "}\n"
            "\n"
            "pub fn own() {}\n"
        )
        # ported: the doc line and bar (lines 3-6); own: everything else
        self.assertEqual(classify_counts(text), (4, 0))

    def test_doc_marker_on_a_const_ends_at_the_semicolon(self):
        text = (
            "/// lazer: Foo.X\n"
            "pub const X: f64 = 1.0;\n"
            "\n"
            "pub const Y: f64 = 2.0;\n"
        )
        self.assertEqual(classify_counts(text), (2, 0))

    def test_marker_in_the_module_doc_marks_the_whole_file(self):
        text = "//! lazer: Foo.cs Foo\npub fn anything() {}\n"
        self.assertEqual(classify_counts(text), (0, 0))

    def test_comment_marker_in_a_body_marks_the_next_statement_only(self):
        text = (
            "pub fn f() {\n"
            "    // lazer: Foo.bar\n"
            "    let a = 1;\n"
            "    let b = 2;\n"
            "}\n"
        )
        self.assertEqual(classify_counts(text), (3, 0))

    def test_braces_in_strings_do_not_end_the_item(self):
        text = (
            '/// lazer: Foo\n'
            'pub fn f() -> &\'static str { "}" }\n'
            "pub fn g() {}\n"
        )
        self.assertEqual(classify_counts(text), (1, 0))

    def test_pure_stable_file_counts_as_stable_as_before(self):
        text = "// stable: matched to captures\npub fn x() {}\n"
        self.assertEqual(classify_counts(text), (0, 2))

    def test_unmarked_file_is_all_own(self):
        self.assertEqual(classify_counts("pub fn x() {}\n"), (1, 0))


class HiddenLazerDocLines(unittest.TestCase):
    def test_unmarked_items_in_a_whole_file_lazer_doc_file_are_hidden(self):
        text = (
            "//! lazer: Foo.cs Foo\n"
            "pub fn a() {}\n"
            "pub fn b() {}\n"
        )
        # The whole-file rule counts everything as ported...
        self.assertEqual(classify_counts(text), (0, 0))
        # ...but only the doc's own item carries a mark; b's line is hidden by the rule.
        self.assertEqual(hidden_lazer_doc_lines(text), 1)

    def test_explicitly_marked_items_are_not_hidden(self):
        text = (
            "//! lazer: Foo.cs Foo\n"
            "/// lazer: Foo.a\n"
            "pub fn a() {}\n"
            "/// lazer: Foo.b\n"
            "pub fn b() {}\n"
        )
        self.assertEqual(hidden_lazer_doc_lines(text), 0)

    def test_blank_lines_between_items_count_as_hidden_like_own_lines(self):
        text = (
            "//! lazer: Foo.cs Foo\n"
            "pub fn a() {}\n"
            "\n"
            "pub fn b() {}\n"
        )
        self.assertEqual(hidden_lazer_doc_lines(text), 2)

    def test_no_whole_file_doc_means_nothing_is_hidden(self):
        text = (
            "//! own module doc\n"
            "/// lazer: Foo.a\n"
            "pub fn a() {}\n"
            "pub fn own() {}\n"
        )
        self.assertEqual(hidden_lazer_doc_lines(text), 0)
        # And classify_counts still counts only the unmarked lines as own.
        self.assertEqual(classify_counts(text), (2, 0))

    def test_a_lazer_doc_after_the_first_code_line_is_not_a_whole_file_doc(self):
        text = "pub fn x() {}\n//! lazer: Foo.cs Foo\npub fn y() {}\n"
        self.assertEqual(hidden_lazer_doc_lines(text), 0)

    def test_stable_and_unmarked_files_hide_nothing(self):
        self.assertEqual(hidden_lazer_doc_lines("// stable: matched to captures\npub fn x() {}\n"), 0)
        self.assertEqual(hidden_lazer_doc_lines("pub fn x() {}\n"), 0)


class _FakeRun:
    """One canned subprocess result, for the fake `run` callables below."""

    def __init__(self, stdout="", stderr="", returncode=0):
        self.stdout, self.stderr, self.returncode = stdout, stderr, returncode


def _deps_run(host, win_dup, native_dup):
    """A fake run(): canned cargo metadata/tree/rustc answers. win_dup/native_dup are tree outputs
    (or a failing _FakeRun). Records every command it was asked to run."""
    seen = []

    def fake(cmd):
        seen.append(list(cmd))
        if cmd[:2] == ["cargo", "metadata"]:
            return _FakeRun(json.dumps({"packages": [1, 2, 3]}))
        if cmd[:1] == ["rustc"]:
            return _FakeRun(f"rustc 1.0\nhost: {host}\n")
        if cmd[:2] == ["cargo", "tree"]:
            canned = win_dup if WINDOWS_TARGET in cmd else native_dup
            return canned if isinstance(canned, _FakeRun) else _FakeRun(stdout=canned)
        raise AssertionError(f"unexpected command {cmd}")

    return fake, seen


class DepsMeasures(unittest.TestCase):
    def test_windows_budget_tracks_the_windows_target_on_a_mac_host(self):
        fake, seen = _deps_run("aarch64-apple-darwin", "bitflags v2.0\nbitflags v1.0\n", "wasm-bindgen v0.2\nwasm-bindgen v0.1\n")
        vals = measure_deps(fake)
        self.assertEqual(vals["deps_total"], 3)
        # deps_duplicated is the --target x86_64-pc-windows-msvc count, even on this host...
        self.assertEqual(vals["deps_duplicated"], 1)
        # ...and the native count is shown alongside it.
        self.assertEqual(vals["deps_duplicated_native"], 1)
        win_tree = [c for c in seen if c[:2] == ["cargo", "tree"] and WINDOWS_TARGET in c]
        self.assertEqual(len(win_tree), 1)

    def test_no_native_key_on_the_windows_host_itself(self):
        fake, seen = _deps_run(WINDOWS_TARGET, "bitflags v2.0\n", "unused v1\n")
        vals = measure_deps(fake)
        self.assertEqual(vals["deps_duplicated"], 1)
        self.assertNotIn("deps_duplicated_native", vals)
        # exactly today's single tree run on Windows
        self.assertEqual(len([c for c in seen if c[:2] == ["cargo", "tree"]]), 1)

    def test_a_failing_tree_leaves_the_key_out_instead_of_aborting(self):
        fake, _ = _deps_run("aarch64-apple-darwin", _FakeRun(stderr="no target", returncode=101), "wasm-bindgen v0.2\n")
        vals = measure_deps(fake)
        self.assertNotIn("deps_duplicated", vals)
        self.assertEqual(vals["deps_duplicated_native"], 1)

    def test_count_duplicated_ignores_non_top_level_lines(self):
        tree = "bitflags v2.0\nbitflags v1.0\n└── serde v1.0\n\n(hashbrown v0.1)\n"
        self.assertEqual(count_duplicated(tree), 1)

    def test_parse_host_triple(self):
        self.assertEqual(parse_host_triple("rustc 1.0\nhost: x86_64-pc-windows-msvc\nrelease: 1.0\n"), "x86_64-pc-windows-msvc")
        self.assertEqual(parse_host_triple("no host line\n"), "")


class ExeMeasures(unittest.TestCase):
    def test_unix_host_measures_osu_rs_as_native_not_as_the_windows_exe(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            (root / "osu-rs").write_bytes(b"x" * 1048576)
            self.assertEqual(measure_exe(root, exe_suffix=""), {"exe_mb_native": 1.0})

    def test_a_present_windows_exe_still_counts_as_exe_mb_on_unix(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            (root / "osu-rs.exe").write_bytes(b"x" * 2097152)
            (root / "osu-rs").write_bytes(b"x" * 1048576)
            self.assertEqual(measure_exe(root, exe_suffix=""), {"exe_mb": 2.0, "exe_mb_native": 1.0})

    def test_windows_host_emits_only_exe_mb_as_before(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            (root / "osu-rs.exe").write_bytes(b"x" * 1048576)
            self.assertEqual(measure_exe(root, exe_suffix=".exe"), {"exe_mb": 1.0})


class MeasureVerdict(unittest.TestCase):
    def test_missing_windows_exe_is_unsupported_not_a_failure_on_unix(self):
        verdict, failed = measure_verdict("exe_mb", None, 20.5, is_windows=False, is_windows_target_host=False)
        self.assertFalse(failed)
        self.assertIn("unsupported", verdict)
        _v, failed_win = measure_verdict("exe_mb", None, 20.5, is_windows=True, is_windows_target_host=True)
        self.assertTrue(failed_win)  # today's Windows behaviour is unchanged

    def test_native_measures_are_informational_until_a_budget_is_set(self):
        _v, failed = measure_verdict("deps_duplicated_native", 9, None, is_windows=False, is_windows_target_host=False)
        self.assertFalse(failed)
        verdict, failed = measure_verdict("deps_duplicated_native", 9, 6, is_windows=False, is_windows_target_host=False)
        self.assertTrue(failed)
        self.assertEqual(verdict, "OVER BUDGET")

    def test_a_native_budget_in_the_file_never_fails_the_windows_host(self):
        _v, failed = measure_verdict("deps_duplicated_native", None, 6, is_windows=True, is_windows_target_host=True)
        self.assertFalse(failed)
        _v, failed = measure_verdict("exe_mb_native", None, 20.5, is_windows=True, is_windows_target_host=True)
        self.assertFalse(failed)

    def test_existing_rules_are_unchanged(self):
        self.assertEqual(measure_verdict("deps_duplicated", 7, 6, is_windows=True, is_windows_target_host=True), ("OVER BUDGET", True))
        self.assertEqual(measure_verdict("deps_duplicated", 6, 6, is_windows=True, is_windows_target_host=True), ("ok", False))
        self.assertEqual(measure_verdict("unused_deps", None, 0, is_windows=True, is_windows_target_host=True), ("did not run", False))
        self.assertEqual(measure_verdict("own_x", 1, None, is_windows=True, is_windows_target_host=True), ("NO BUDGET", True))


if __name__ == "__main__":
    unittest.main()
