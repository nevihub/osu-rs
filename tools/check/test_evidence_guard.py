"""Tests for evidence_guard.py. Run: python3 -I -B tools/check/test_evidence_guard.py"""
import json
import sys
import tempfile
import unittest
from difflib import unified_diff
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import evidence_guard as eg  # noqa: E402


def make_diff(path, before, after, *, new_file=False, deleted_file=False, extra_headers=()):
    old = [line if line.endswith("\n") else line + "\n" for line in before]
    new = [line if line.endswith("\n") else line + "\n" for line in after]
    header = f"diff --git a/{path} b/{path}\n"
    if new_file:
        header += "new file mode 100644\n"
    if deleted_file:
        header += "deleted file mode 100644\n"
    header += "".join(f"{line}\n" for line in extra_headers)
    body = "".join(
        unified_diff(
            old,
            new,
            fromfile="/dev/null" if new_file else f"a/{path}",
            tofile="/dev/null" if deleted_file else f"b/{path}",
            lineterm="\n",
        )
    )
    return header + body


def codes(diff_text):
    files = eg.parse_unified_diff(diff_text)
    return [violation.code for violation in eg.scan_diff_files(files)]


def diff_report(diff_text, **kwargs):
    return eg.evaluate_diff(diff_text.encode("utf-8"), **kwargs)


def valid_review(diff_text, *, author="alice", reviewer="astra", **overrides):
    import hashlib

    review = {
        "schema": eg.REVIEW_SCHEMA,
        "author": author,
        "reviewer": reviewer,
        "diff_sha256": hashlib.sha256(diff_text.encode("utf-8")).hexdigest(),
        "verdict": "approved",
        "findings": [],
        "notes": "checked",
    }
    review.update(overrides)
    return review


class DiffParserTests(unittest.TestCase):
    def test_parses_git_diff_files_hunks_and_line_numbers(self):
        diff = make_diff("crates/osu-core/src/lib.rs", ["a\n", "b\n"], ["a\n", "c\n"])
        files = eg.parse_unified_diff(diff)
        self.assertEqual(len(files), 1)
        self.assertEqual(files[0].path, "crates/osu-core/src/lib.rs")
        self.assertEqual(files[0].change, "modified")
        removed = [line for hunk in files[0].hunks for line in hunk.lines if line.tag == "-"]
        added = [line for hunk in files[0].hunks for line in hunk.lines if line.tag == "+"]
        self.assertEqual([(line.old_lineno, line.text) for line in removed], [(2, "b")])
        self.assertEqual([(line.new_lineno, line.text) for line in added], [(2, "c")])

    def test_parses_multiple_files_and_new_deleted_modes(self):
        diff = (
            make_diff("crates/osu-core/src/a.rs", ["a\n"], ["b\n"])
            + make_diff("crates/osu-core/tests/new.rs", [], ["fn x() {}\n"], new_file=True)
            + make_diff("crates/osu-core/src/old.rs", ["x\n"], [], deleted_file=True)
        )
        files = eg.parse_unified_diff(diff)
        self.assertEqual([fd.path for fd in files], [
            "crates/osu-core/src/a.rs",
            "crates/osu-core/tests/new.rs",
            "crates/osu-core/src/old.rs",
        ])
        self.assertEqual([fd.change for fd in files], ["modified", "added", "deleted"])

    def test_hunk_line_count_handles_content_starting_with_dashes(self):
        diff = (
            "diff --git a/crates/osu-core/src/a.rs b/crates/osu-core/src/a.rs\n"
            "--- a/crates/osu-core/src/a.rs\n"
            "+++ b/crates/osu-core/src/a.rs\n"
            "@@ -1,2 +1,2 @@\n"
            "- --- old\n"
            "+ +++ new\n"
            " context\n"
        )
        files = eg.parse_unified_diff(diff)
        self.assertEqual([line.text for line in files[0].hunks[0].lines], [" --- old", " +++ new", "context"])

    def test_non_diff_or_truncated_hunk_fails_closed(self):
        with self.assertRaises(eg.GuardInputError):
            eg.parse_unified_diff("not a diff\n")
        with self.assertRaises(eg.GuardInputError):
            eg.parse_unified_diff(
                "diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1,2 +1,2 @@\n-old\n"
            )

    def test_binary_diff_on_protected_path_is_flagged(self):
        diff = (
            "diff --git a/reference/golden/x.png b/reference/golden/x.png\n"
            "index aaa..bbb 100644\n"
            "Binary files a/reference/golden/x.png and b/reference/golden/x.png differ\n"
        )
        self.assertIn("fixture.changed", codes(diff))


class AssertionAndTestWeakeningTests(unittest.TestCase):
    def test_clean_source_change_passes_without_review(self):
        diff = make_diff(
            "crates/osu-core/src/lib.rs",
            ["pub fn value() -> i32 {\n", "    1\n", "}\n"],
            ["pub fn value() -> i32 {\n", "    2\n", "}\n"],
        )
        report = diff_report(diff)
        self.assertTrue(report["ok"])
        self.assertEqual(report["violations"], [])
        self.assertFalse(report["review"]["required"])

    def test_removed_assertion_is_blocked(self):
        diff = make_diff(
            "crates/osu-core/tests/it/value.rs",
            ["fn check() {\n", "    assert_eq!(value(), 1);\n", "}\n"],
            ["fn check() {\n", "}\n"],
        )
        found = codes(diff)
        self.assertIn("assertion.removed", found)

    def test_replaced_assertion_is_flagged(self):
        diff = make_diff(
            "crates/osu-core/src/lib.rs",
            ["    assert_eq!(a, 1);\n"],
            ["    assert_eq!(a, 2);\n"],
        )
        self.assertIn("assertion.removed", codes(diff))

    def test_trivial_or_weakened_assertion_is_caught(self):
        cases = [
            "    assert!(true);\n",
            "    assert!(result.is_ok() || true);\n",
            "    assert_eq!(x, x);\n",
            "    assert True\n",
            "    self.assertTrue(True)\n",
        ]
        for line in cases:
            diff = make_diff("crates/osu-core/tests/it/value.rs", [], [line], new_file=False)
            self.assertIn("assertion.weakened", codes(diff), line)

    def test_adding_an_assertion_or_a_new_test_is_allowed(self):
        diff = make_diff(
            "crates/osu-core/tests/it/value.rs",
            ["fn check() {\n", "    assert_eq!(a, 1);\n", "}\n"],
            ["fn check() {\n", "    assert_eq!(a, 1);\n", "    assert_eq!(b, 2);\n", "}\n"],
        )
        self.assertEqual(codes(diff), [])
        new_test = make_diff(
            "crates/osu-core/tests/it/brand_new.rs",
            [],
            ["#[test]\n", "fn brand_new_test() {\n", "    assert_eq!(1 + 1, 2);\n", "}\n"],
            new_file=True,
        )
        self.assertEqual(codes(new_test), [])

    def test_removing_test_attribute_function_or_module_is_caught(self):
        for before, after, expected in [
            (["#[test]\n", "fn x() {}\n"], ["fn x() {}\n"], "test.removed"),
            (["#[test]\n", "fn x() {}\n"], ["#[test]\n"], "test.removed"),
            (["mod helper;\n"], [], "test.removed"),
            (["#[cfg(test)]\n", "mod tests {}\n"], ["mod tests {}\n"], "test.weakened"),
            (["#[should_panic]\n", "fn x() {}\n"], ["fn x() {}\n"], "test.weakened"),
        ]:
            diff = make_diff("crates/osu-core/tests/it/value.rs", before, after)
            self.assertIn(expected, codes(diff), (before, after))

    def test_removing_test_helper_call_is_caught(self):
        diff = make_diff(
            "crates/osu-core/tests/it/value.rs",
            ["    compare_oracle(&actual, &expected);\n", "}\n"],
            ["}\n"],
        )
        self.assertIn("test.weakened", codes(diff))

    def test_removed_inline_test_attribute_in_source_is_caught(self):
        diff = make_diff(
            "crates/osu-core/src/lib.rs",
            ["#[cfg(test)]\n", "mod tests {\n", "    #[test]\n", "    fn x() { assert_eq!(1, 1); }\n", "}\n"],
            ["#[cfg(test)]\n", "mod tests {\n", "    fn x() { assert_eq!(1, 1); }\n", "}\n"],
        )
        self.assertIn("test.removed", codes(diff))

    def test_deleted_test_file_is_caught(self):
        diff = make_diff("crates/osu-core/tests/it/value.rs", ["#[test]\n", "fn x() {}\n"], [], deleted_file=True)
        self.assertIn("test.removed", codes(diff))

    def test_early_return_dead_code_and_cfg_gate_in_tests_are_caught(self):
        for added, expected in [
            ("    return;\n", "skip.early_return"),
            ("    if false {\n", "skip.dead_code"),
            ("    #[cfg(feature = \"x\")]\n", "test.cfg_added"),
        ]:
            diff = make_diff(
                "crates/osu-core/tests/it/value.rs",
                ["fn check() {\n", "}\n"],
                ["fn check() {\n", added, "}\n"],
            )
            self.assertIn(expected, codes(diff), added)


class ToleranceTests(unittest.TestCase):
    def test_increased_tolerance_is_caught_as_weakened(self):
        diff = make_diff(
            "crates/osu-pp/tests/stars_golden.rs",
            ["const TOLERANCE: f64 = 1e-12;\n"],
            ["const TOLERANCE: f64 = 1e-6;\n"],
        )
        found = codes(diff)
        self.assertIn("tolerance.weakened", found)

    def test_changed_or_removed_tolerance_needs_review(self):
        changed = make_diff(
            "crates/osu-lazer/tests/it/song_select_drag.rs",
            ["let tolerance = if t == 6300.0 { 6.0 } else { 0.5 };\n"],
            ["let tolerance = if t == 6300.0 { 1.0 } else { 0.5 };\n"],
        )
        self.assertIn("tolerance.changed", codes(changed))
        removed = make_diff(
            "crates/osu-ui/tests/it/units.rs",
            ["const TOLERANCE: f64 = 1e-3;\n"],
            [],
        )
        self.assertIn("tolerance.removed", codes(removed))

    def test_new_tolerance_in_a_test_is_flagged(self):
        diff = make_diff(
            "crates/osu-ui/tests/it/units.rs",
            [],
            ["fn x() { assert!((a - b).abs() < 1e-3); }\n"],
        )
        self.assertIn("tolerance.added", codes(diff))


class SkipAndIgnoreTests(unittest.TestCase):
    def test_added_ignore_or_skip_is_blocked(self):
        cases = [
            ("crates/osu-lazer/tests/it/foo.rs", "#[ignore]\n"),
            ("crates/osu-lazer/tests/it/foo.rs", "    skipped!(\"missing data\");\n"),
            ("crates/osu-lazer/tests/it/foo.rs", "    if std::env::var(\"OSU_RS_ALLOW_SKIP\") == Ok(\"1\".into()) {}\n"),
            ("tools/differential/test_tools.py", "@unittest.skip(\"because\")\n"),
            ("tools/differential/test_tools.py", "    self.skipTest(\"because\")\n"),
        ]
        for path, line in cases:
            diff = make_diff(path, [], [line])
            self.assertIn("skip.added", codes(diff), line)

    def test_removing_an_ignore_is_not_a_weakening(self):
        diff = make_diff(
            "crates/osu-lazer/tests/it/foo.rs",
            ["#[ignore]\n", "fn x() {}\n"],
            ["fn x() {}\n"],
        )
        self.assertNotIn("skip.added", codes(diff))


class CIAndBudgetTests(unittest.TestCase):
    def test_workflow_exclusion_and_command_removal_are_caught(self):
        added = make_diff(
            ".github/workflows/checks.yml",
            ["      - name: Tests\n"],
            ["      - name: Tests\n", "        continue-on-error: true\n"],
        )
        self.assertIn("ci.exclusion", codes(added))
        removed = make_diff(
            ".github/workflows/checks.yml",
            ["        run: python3 -I tools/ci/run_tests.py --locked --no-fail-fast\n"],
            [],
        )
        self.assertIn("ci.exclusion", codes(removed))

    def test_reference_list_add_and_remove_and_malformed_are_caught(self):
        path = "tools/ci/needs-reference-data.txt"
        added = make_diff(path, ["# comment\n"], ["# comment\n", "osu-app app::tests::x\n"])
        found = codes(added)
        self.assertIn("reference_list.changed", found)
        self.assertIn("ci.exclusion", found)
        removed = make_diff(path, ["osu-app app::tests::x\n"], [])
        self.assertIn("reference_list.changed", codes(removed))
        malformed = make_diff(path, [], ["only-one-field\n"])
        self.assertIn("reference_list.malformed", codes(malformed))

    def test_runner_and_merge_and_nextest_config_weakening_are_caught(self):
        runner = make_diff(
            "tools/ci/run_tests.py",
            ["    tests = read_list(LIST.read_text(encoding=\"utf-8\"))\n"],
            ["    tests = {}\n"],
        )
        self.assertIn("ci.exclusion", codes(runner))
        merge = make_diff(
            "tools/orch/check-merge.sh",
            ["  if run_logged clippy cargo clippy -- -D warnings; then\n"],
            ["  if true || cargo clippy -- -D warnings; then\n"],
        )
        self.assertIn("ci.exclusion", codes(merge))
        config = make_diff(
            ".config/nextest.toml",
            ["threads-required = \"num-cpus\"\n"],
            [],
        )
        found = codes(config)
        self.assertIn("test_config.changed", found)
        self.assertIn("test_config.weakened", found)
        cargo = make_diff("Cargo.toml", [], ["autotests = false\n"])
        self.assertIn("test.weakened", codes(cargo))

    def test_budget_increase_and_check_script_changes_are_caught(self):
        speed = make_diff(
            "tools/check/speed-budgets.json",
            [' "playfield_argon_ms": {\n', '  "budget": 180,\n', " },\n"],
            [' "playfield_argon_ms": {\n', '  "budget": 190,\n', " },\n"],
        )
        found = codes(speed)
        self.assertIn("budget.changed", found)
        self.assertIn("budget.increased", found)
        bloat = make_diff(
            "tools/check/bloat-budgets.json",
            ['  "budgets": {\n', '    "deps_duplicated": 6,\n', "  }\n"],
            ['  "budgets": {\n', '    "deps_duplicated": 7,\n', "  }\n"],
        )
        found = codes(bloat)
        self.assertIn("budget.increased", found)
        script = make_diff("tools/check/bloat_budget.py", ["LIMIT = 5\n"], ["LIMIT = 6\n"])
        self.assertIn("budget.changed", codes(script))

    def test_protected_fixture_lock_guard_and_evidence_tool_paths_are_caught(self):
        for path, expected in [
            ("Cargo.lock", "lock.changed"),
            ("tools/differential/fixtures.sha256", "lock.changed"),
            ("crates/osu-ui/tests/fixtures/framework.json", "fixture.changed"),
            ("reference/golden/ui/x.json", "fixture.changed"),
            ("tools/check/evidence_guard.py", "guard.changed"),
            ("tools/check/test_evidence_guard.py", "guard.changed"),
            ("tools/check/evidence.md", "guard.changed"),
            ("tools/test-support/skip.rs", "guard.changed"),
            ("tools/ui-compare/ui_compare.py", "evidence_tool.changed"),
            ("crates/osu-lazer/check/playfield_pixels.py", "evidence_tool.changed"),
        ]:
            diff = make_diff(path, ["old\n"], ["new\n"])
            self.assertIn(expected, codes(diff), path)

    def test_docs_and_unrelated_source_changes_pass(self):
        docs = make_diff("docs/QUALITY.md", ["old text\n"], ["new text\n"])
        self.assertEqual(codes(docs), [])
        source = make_diff("crates/osu-app/src/hub.rs", ["let a = 1;\n"], ["let a = 2;\n"])
        self.assertEqual(codes(source), [])


class ReviewTests(unittest.TestCase):
    def risky_diff(self):
        return make_diff(
            "crates/osu-core/tests/it/value.rs",
            ["    assert_eq!(value(), 1);\n"],
            ["    assert_eq!(value(), 2);\n"],
        )

    def test_risky_diff_without_review_is_blocked(self):
        report = diff_report(self.risky_diff())
        self.assertFalse(report["ok"])
        self.assertTrue(report["review"]["required"])
        self.assertFalse(report["review"]["supplied"])
        self.assertIn("review", report["review"]["errors"][0].lower())

    def test_valid_independent_review_bound_to_exact_diff_is_accepted(self):
        diff = self.risky_diff()
        report = diff_report(diff, author="alice", review=valid_review(diff, author="alice", reviewer="astra"))
        self.assertTrue(report["ok"])
        self.assertTrue(report["review"]["accepted"])
        self.assertEqual(report["review"]["reviewer"], "astra")

    def test_review_bound_to_another_diff_is_stale(self):
        diff = self.risky_diff()
        review = valid_review(diff)
        changed = diff + "\n"
        report = diff_report(changed, author="alice", review=review)
        self.assertFalse(report["ok"])
        self.assertTrue(any("does not match the exact diff" in error for error in report["review"]["errors"]))

    def test_self_approval_and_generic_actor_are_rejected(self):
        diff = self.risky_diff()
        for review, author in [
            (valid_review(diff, author="alice", reviewer="Alice"), "alice"),
            (valid_review(diff, author="alice", reviewer=" alice "), "alice"),
            (valid_review(diff, author="alice", reviewer="self"), "alice"),
            (valid_review(diff, author="alice", reviewer="astra"), "bob"),
        ]:
            report = diff_report(diff, author=author, review=review)
            self.assertFalse(report["ok"], (review, author))

    def test_review_requires_author_and_approved_verdict_and_clean_findings(self):
        diff = self.risky_diff()
        no_author = diff_report(diff, review=valid_review(diff))
        self.assertFalse(no_author["ok"])
        self.assertTrue(any("--author" in error for error in no_author["review"]["errors"]))
        rejected = valid_review(diff, verdict="changes_requested")
        self.assertFalse(diff_report(diff, author="alice", review=rejected)["ok"])
        blocker = valid_review(diff, findings=[{"severity": "blocker", "message": "still broken"}])
        self.assertFalse(diff_report(diff, author="alice", review=blocker)["ok"])
        resolved = valid_review(diff, findings=[{"severity": "blocker", "resolved": True, "message": "fixed"}])
        self.assertTrue(diff_report(diff, author="alice", review=resolved)["ok"])

    def test_review_cannot_smuggle_unknown_skip_fields(self):
        diff = self.risky_diff()
        review = valid_review(diff, skip=True)
        report = diff_report(diff, author="alice", review=review)
        self.assertFalse(report["ok"])
        self.assertTrue(any("unsupported review field" in error for error in report["review"]["errors"]))

    def test_clean_diff_with_bad_review_still_fails_closed(self):
        clean = make_diff("docs/QUALITY.md", ["a\n"], ["b\n"])
        report = diff_report(clean, author="alice", review=valid_review(clean, verdict="nope"))
        self.assertFalse(report["ok"])

    def test_cli_diff_exit_codes_and_json(self):
        diff = self.risky_diff()
        with tempfile.TemporaryDirectory() as tmp:
            diff_path = Path(tmp) / "change.diff"
            diff_path.write_bytes(diff.encode("utf-8"))
            review_path = Path(tmp) / "review.json"
            review_path.write_text(json.dumps(valid_review(diff)), encoding="utf-8")
            self.assertEqual(eg.main(["diff", str(diff_path), "--json"]), 1)
            self.assertEqual(
                eg.main(["diff", str(diff_path), "--author", "alice", "--review", str(review_path), "--json"]),
                0,
            )
            bad_review = Path(tmp) / "bad.json"
            bad_review.write_text("{not json", encoding="utf-8")
            self.assertEqual(eg.main(["diff", str(diff_path), "--author", "alice", "--review", str(bad_review)]), 2)

    def test_cli_rejects_unknown_skip_flags(self):
        with self.assertRaises(SystemExit) as raised:
            eg.main(["diff", "--skip"])
        self.assertEqual(raised.exception.code, 2)

    def test_malformed_diff_input_is_an_input_error(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "not.diff"
            path.write_text("this is not a unified diff\n", encoding="utf-8")
            self.assertEqual(eg.main(["diff", str(path)]), 2)


def inventory_fixture():
    return {
        "test-count": 4,
        "rust-suites": {
            "osu-app::it": {
                "package-name": "osu-app",
                "binary-id": "osu-app::it",
                "testcases": {
                    "app::tests::needs_data": {"ignored": False, "filter-match": {"status": "matches"}},
                    "app::tests::public": {"ignored": False, "filter-match": {"status": "matches"}},
                },
            },
            "osu-lazer::it": {
                "package-name": "osu-lazer",
                "binary-id": "osu-lazer::it",
                "testcases": {
                    "lazer::tests::needs_data": {"ignored": False, "filter-match": {"status": "matches"}},
                    "lazer::tests::public": {"ignored": False, "filter-match": {"status": "matches"}},
                },
            },
        },
    }


def results_fixture(lines, *, underscore_name=True):
    events = [
        {"type": "suite", "event": "started", "test_count": 1,
         "nextest": {"crate": "osu_app", "test_binary": "it", "kind": "test"}},
    ]
    for test_name, status in lines:
        prefix = "osu_app::it" if underscore_name else "osu-app::it"
        events.append({"type": "test", "event": "started", "name": f"{prefix}${test_name}"})
        events.append({"type": "test", "event": status, "name": f"{prefix}${test_name}", "exec_time": 0.01})
    events.append({"type": "suite", "event": "ok", "passed": sum(s == "ok" for _, s in lines),
                   "failed": sum(s == "failed" for _, s in lines),
                   "ignored": sum(s == "ignored" for _, s in lines), "filtered_out": 0})
    return "\n".join(json.dumps(event) for event in events) + "\n"


def list_fixture(entries):
    text = "# header comment\n"
    for binary, test in entries:
        text += f"{binary} {test}\n"
    return text


class PrivateVerifyTests(unittest.TestCase):
    def verify(self, entries, result_lines, crates=("osu-app",), *, underscore_name=True, inventory=None, results=None):
        inv = json.dumps(inventory if inventory is not None else inventory_fixture())
        res = results if results is not None else results_fixture(result_lines, underscore_name=underscore_name)
        return eg.verify_private(inv, res, list_fixture(entries), list(crates))

    def test_reconciles_real_nextest_inventory_libtest_results_and_list(self):
        report = self.verify(
            [("osu-app::it", "app::tests::needs_data")],
            [("app::tests::needs_data", "ok")],
        )
        self.assertTrue(report["ok"])
        self.assertEqual(report["list"]["required"], 1)
        self.assertEqual(report["list"]["passed"], 1)
        self.assertEqual(report["violations"], [])

    def test_real_nextest_libtest_naming_for_lib_test_and_bin_targets(self):
        inventory = {
            "rust-suites": {
                "test-json": {
                    "package-name": "test-json", "binary-id": "test-json",
                    "binary-name": "test_json", "kind": "lib",
                    "testcases": {"from_lib": {"ignored": False}},
                },
                "test-json::t1": {
                    "package-name": "test-json", "binary-id": "test-json::t1",
                    "binary-name": "t1", "kind": "test",
                    "testcases": {"from_t1": {"ignored": False}},
                },
                "test-json::bin/test-json": {
                    "package-name": "test-json", "binary-id": "test-json::bin/test-json",
                    "binary-name": "test-json", "kind": "bin",
                    "testcases": {"from_main": {"ignored": False}},
                },
            },
        }
        results = "\n".join([
            '{"type":"suite","event":"started","test_count":1,"nextest":{"crate":"test-json","test_binary":"t1","kind":"test"}}',
            '{"type":"test","event":"started","name":"test-json::t1$from_t1"}',
            '{"type":"test","event":"ok","name":"test-json::t1$from_t1","exec_time":0.01}',
            '{"type":"suite","event":"ok","passed":1,"failed":0,"ignored":0}',
            '{"type":"suite","event":"started","test_count":1,"nextest":{"crate":"test-json","test_binary":"test_json","kind":"lib"}}',
            '{"type":"test","event":"started","name":"test-json::test_json$from_lib"}',
            '{"type":"test","event":"ok","name":"test-json::test_json$from_lib","exec_time":0.01}',
            '{"type":"suite","event":"ok","passed":1,"failed":0,"ignored":0}',
            '{"type":"suite","event":"started","test_count":1,"nextest":{"crate":"test-json","test_binary":"test-json","kind":"bin"}}',
            '{"type":"test","event":"started","name":"test-json::test-json$from_main"}',
            '{"type":"test","event":"ok","name":"test-json::test-json$from_main","exec_time":0.01}',
            '{"type":"suite","event":"ok","passed":1,"failed":0,"ignored":0}',
        ]) + "\n"
        report = self.verify(
            [("test-json", "from_lib"), ("test-json::t1", "from_t1"), ("test-json::bin/test-json", "from_main")],
            [], crates=("test-json",), inventory=inventory, results=results,
        )
        self.assertTrue(report["ok"], report["violations"])
        self.assertEqual(report["list"]["passed"], 3)

    def test_accepts_hyphenated_libtest_binary_names_and_retry_suffixes(self):
        report = self.verify(
            [("osu-app::it", "app::tests::needs_data")],
            [("app::tests::needs_data", "ok")],
            underscore_name=False,
        )
        self.assertTrue(report["ok"])
        results = (
            '{"type":"suite","event":"started","test_count":1}\n'
            '{"type":"test","event":"started","name":"osu_app::it@stress-0$app::tests::needs_data"}\n'
            '{"type":"test","event":"failed","name":"osu_app::it@stress-0$app::tests::needs_data#0"}\n'
            '{"type":"test","event":"ok","name":"osu_app::it@stress-0$app::tests::needs_data#1"}\n'
            '{"type":"suite","event":"ok","passed":1,"failed":0,"ignored":0}\n'
        )
        report = self.verify([("osu-app::it", "app::tests::needs_data")], [], results=results)
        self.assertTrue(report["ok"], report["violations"])

    def test_stale_list_entry_in_requested_crate_fails_closed(self):
        report = self.verify(
            [("osu-app::it", "app::tests::renamed_away")],
            [("app::tests::renamed_away", "ok")],
        )
        found = [v["code"] for v in report["violations"]]
        self.assertFalse(report["ok"])
        self.assertIn("list.stale", found)
        self.assertIn("result.unknown", found)

    def test_missing_required_result_fails_closed(self):
        report = self.verify(
            [("osu-app::it", "app::tests::needs_data"), ("osu-app::it", "app::tests::public")],
            [("app::tests::needs_data", "ok")],
        )
        found = [v["code"] for v in report["violations"]]
        self.assertIn("required.missing_result", found)
        self.assertFalse(report["ok"])

    def test_required_ignored_or_failed_result_fails_closed(self):
        for status, expected in [("ignored", "required.not_run"), ("failed", "required.failed")]:
            report = self.verify(
                [("osu-app::it", "app::tests::needs_data")],
                [("app::tests::needs_data", status)],
            )
            self.assertIn(expected, [v["code"] for v in report["violations"]])
            self.assertFalse(report["ok"])

    def test_result_unknown_to_inventory_fails_closed(self):
        report = self.verify(
            [("osu-app::it", "app::tests::needs_data")],
            [("app::tests::needs_data", "ok"), ("app::tests::ghost", "ok")],
        )
        self.assertIn("result.unknown", [v["code"] for v in report["violations"]])

    def test_unrequested_crate_entries_are_out_of_scope(self):
        report = self.verify(
            [("osu-app::it", "app::tests::needs_data"), ("osu-lazer::it", "lazer::tests::gone")],
            [("app::tests::needs_data", "ok")],
            crates=("osu-app",),
        )
        self.assertTrue(report["ok"], report["violations"])
        self.assertEqual(report["list"]["relevant"], 1)

    def test_platform_absences_require_native_inventory_and_exact_annotation(self):
        inv = inventory_fixture()
        line = "osu-app::it app::tests::gone # cfg(windows)"
        def absent():
            raw = json.dumps(inv)
            return eg.platform_absences(line, raw, eg.parse_inventory_json(raw))
        self.assertFalse(absent())
        platforms = {"host": {"platform": {"triple": "x86_64-unknown-linux-gnu"}}, "targets": []}
        inv["rust-build-meta"] = {"platforms": platforms}
        self.assertEqual(len(absent()), 1)
        line = line.replace("gone", "needs_data")
        self.assertFalse(absent())
        line = "osu-app::it app::tests::gone # cfg(windows)"
        platforms["host"]["platform"]["triple"] = "x86_64-pc-windows-msvc"
        self.assertFalse(absent())
        line = line.replace("cfg(windows)", "cfg(not(windows))")
        self.assertEqual(len(absent()), 1)
        platforms["targets"] = ["cross"]
        self.assertFalse(absent())

    def test_requested_stale_lazer_entry_is_in_scope(self):
        report = self.verify(
            [("osu-lazer::it", "lazer::tests::gone")],
            [],
            crates=("osu-lazer",),
        )
        self.assertIn("list.stale", [v["code"] for v in report["violations"]])
        self.assertIn("required.missing_result", [v["code"] for v in report["violations"]])

    def test_unknown_requested_crate_and_duplicate_entries_fail_closed(self):
        report = self.verify(
            [("osu-app::it", "app::tests::needs_data")],
            [("app::tests::needs_data", "ok")],
            crates=("missing-crate",),
        )
        self.assertIn("crate.missing", [v["code"] for v in report["violations"]])
        dup = self.verify(
            [("osu-app::it", "app::tests::needs_data"), ("osu-app::it", "app::tests::needs_data")],
            [("app::tests::needs_data", "ok")],
        )
        self.assertIn("list.duplicate", [v["code"] for v in dup["violations"]])

    def test_native_nextest_jsonl_results_are_supported(self):
        results = "\n".join([
            json.dumps({"type": "test", "event": "started", "binary_id": "osu-app::it", "name": "app::tests::needs_data"}),
            json.dumps({"type": "test", "event": "passed", "binary_id": "osu-app::it", "name": "app::tests::needs_data"}),
        ])
        report = self.verify([("osu-app::it", "app::tests::needs_data")], [], results=results)
        self.assertTrue(report["ok"], report["violations"])

    def test_failed_nonrequired_result_and_failed_suite_are_flagged(self):
        report = self.verify(
            [("osu-app::it", "app::tests::needs_data")],
            [("app::tests::needs_data", "ok"), ("app::tests::public", "failed")],
        )
        self.assertIn("result.failed", [v["code"] for v in report["violations"]])
        suite_only = '{"type":"suite","event":"failed","failed":1}\n' + results_fixture(
            [("app::tests::needs_data", "ok")]
        )
        report = self.verify([("osu-app::it", "app::tests::needs_data")], [], results=suite_only)
        self.assertIn("result.suite_failed", [v["code"] for v in report["violations"]])

    def test_malformed_inputs_and_inventory_counts_fail_closed(self):
        inv = inventory_fixture()
        inv["test-count"] = 99
        with self.assertRaises(eg.GuardInputError):
            eg.parse_inventory_json(json.dumps(inv))
        with self.assertRaises(eg.GuardInputError):
            eg.parse_inventory_json("{}")
        with self.assertRaises(eg.GuardInputError):
            eg.parse_results("not json\n")
        with self.assertRaises(eg.GuardInputError):
            eg.parse_results(json.dumps(inventory_fixture()))
        with self.assertRaises(eg.GuardInputError):
            eg.parse_needs_reference_list("one-field-only\n")
        with self.assertRaises(eg.GuardInputError):
            eg.verify_private(json.dumps(inventory_fixture()), results_fixture([]), list_fixture([]), [])

    def test_real_repository_needs_reference_data_format_parses(self):
        entries = eg.parse_needs_reference_list(eg.DEFAULT_NEEDS_LIST.read_text(encoding="utf-8"))
        self.assertGreater(len(entries), 500)
        self.assertIn(eg.TestId("osu-app", "app::consistency::tests::assisted_partial_and_empty_runs_never_enter_history"), entries)
        self.assertIn(eg.TestId("osu-ui::it", "text_input_units::text_lays_out_wraps_and_truncates"), entries)

    def test_cli_private_verification_and_errors(self):
        with tempfile.TemporaryDirectory() as tmp:
            inv_path = Path(tmp) / "inventory.json"
            res_path = Path(tmp) / "results.jsonl"
            list_path = Path(tmp) / "needs-reference-data.txt"
            inv_path.write_text(json.dumps(inventory_fixture()), encoding="utf-8")
            res_path.write_text(results_fixture([("app::tests::needs_data", "ok")]), encoding="utf-8")
            list_path.write_text(list_fixture([("osu-app::it", "app::tests::needs_data")]), encoding="utf-8")
            code = eg.main([
                "verify-private", "--inventory", str(inv_path), "--results", str(res_path),
                "--list", str(list_path), "--crate", "osu-app", "--json",
            ])
            self.assertEqual(code, 0)
            list_path.write_text(list_fixture([("osu-app::it", "app::tests::gone")]), encoding="utf-8")
            code = eg.main([
                "verify-private", "--inventory", str(inv_path), "--results", str(res_path),
                "--list", str(list_path), "--crate", "osu-app",
            ])
            self.assertEqual(code, 1)
            self.assertEqual(eg.main([
                "verify-private", "--inventory", str(inv_path), "--results", str(res_path),
                "--list", str(list_path), "--crate", "osu-app", "--json",
            ]), 1)
            self.assertEqual(eg.main([
                "verify-private", "--inventory", str(Path(tmp) / "missing.json"),
                "--results", str(res_path), "--crate", "osu-app",
            ]), 2)


if __name__ == "__main__":
    unittest.main()
