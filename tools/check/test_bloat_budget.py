"""Tests for the per-block `// lazer:` counting in bloat_budget.py. Run: python3 -I tools/check/test_bloat_budget.py"""
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from bloat_budget import classify_counts, hidden_lazer_doc_lines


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


if __name__ == "__main__":
    unittest.main()
