"""Tests for architecture.py. Run: python3 -I tools/check/test_architecture.py

Synthetic workspaces exercise the manifest resolver and policy without cargo, network or the real
repository. The last test classes check the committed docs/architecture/MAP.md and guides.
"""
from __future__ import annotations

import contextlib
import io
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import architecture  # noqa: E402

ROOT = architecture.ROOT

ARCH_DOC = """# Architecture

## Layout and owners

| Folder | Job | May depend on |
|---|---|---|
| `crates/a` | Alpha rules. | nothing |
| `crates/b` | Beta layer. | `a`, `serde` |
| `tools/lazer-oracle` | Oracle program. | lazer NuGet packages |
| `crates/c` | Gamma layer. | `a`, `b` |
| `reference/golden` | Golden answers. | |
| `crates/d` | Delta app. | every crate above |

## Next section

ignored
"""


def write_crate(root: Path, name: str, extra: str = "") -> None:
    directory = root / "crates" / name
    directory.mkdir(parents=True, exist_ok=True)
    text = f'[package]\nname = "{name}"\nversion = "0.1.0"\nedition = "2024"\n\n{extra}'
    (directory / "Cargo.toml").write_text(text, encoding="utf-8")


class RepoCase(unittest.TestCase):
    def repo(self, *, root_extra: str = "", manifests: dict[str, str] | None = None, doc: str = ARCH_DOC) -> Path:
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        root = Path(temp.name)
        members = '["crates/a", "crates/b", "crates/c", "crates/d"]'
        (root / "Cargo.toml").write_text(
            f'[workspace]\nresolver = "3"\nmembers = {members}\n\n{root_extra}',
            encoding="utf-8",
        )
        (root / "docs").mkdir()
        (root / "docs" / "ARCHITECTURE.md").write_text(doc, encoding="utf-8")
        manifests = manifests or {}
        for name in ("a", "b", "c", "d"):
            write_crate(root, name, manifests.get(name, ""))
        return root

    def assert_error(self, root: Path, *needles: str) -> list[str]:
        errors = architecture.check_repository(root)
        self.assertTrue(errors, "expected architecture errors")
        joined = "\n".join(errors)
        for needle in needles:
            self.assertIn(needle, joined)
        return errors


class OwnerTableTests(unittest.TestCase):
    def test_table_parses_jobs_internal_allowed_and_every_crate_above(self):
        owners = architecture.parse_owners(ARCH_DOC, {"a", "b", "c", "d"})
        self.assertEqual(set(owners), {"a", "b", "c", "d"})
        self.assertEqual(owners["a"].allowed_internal, frozenset())
        self.assertEqual(owners["b"].allowed_internal, frozenset({"a"}))  # external serde filtered out
        self.assertEqual(owners["c"].allowed_internal, frozenset({"a", "b"}))
        self.assertEqual(owners["d"].allowed_internal, frozenset({"a", "b", "c"}))  # only crate rows above
        self.assertEqual(owners["b"].job, "Beta layer.")
        self.assertEqual(owners["a"].rel_dir, "crates/a")

    def test_missing_layout_section_is_an_error(self):
        with self.assertRaisesRegex(architecture.ArchitectureError, "Layout and owners"):
            architecture.parse_owners("# Something else\n", {"a"})

    def test_duplicate_owner_row_is_an_error(self):
        doc = ARCH_DOC.replace("| `crates/c` |", "| `crates/a` | Duplicate. | nothing |\n| `crates/c` |")
        with self.assertRaisesRegex(architecture.ArchitectureError, "duplicate owner row for crate 'a'"):
            architecture.parse_owners(doc, {"a", "b", "c", "d"})

    def test_missing_and_stale_owners_are_reported(self):
        doc = "\n".join(line for line in ARCH_DOC.splitlines() if "`crates/b`" not in line) + "\n"
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        root = Path(temp.name)
        (root / "Cargo.toml").write_text(
            '[workspace]\nresolver = "3"\nmembers = ["crates/a", "crates/b", "crates/c", "crates/d"]\n',
            encoding="utf-8",
        )
        (root / "docs").mkdir()
        (root / "docs" / "ARCHITECTURE.md").write_text(doc, encoding="utf-8")
        for name in ("a", "b", "c", "d"):
            write_crate(root, name)
        errors = architecture.check_repository(root)
        joined = "\n".join(errors)
        self.assertIn("b: workspace member crates/b has no row", joined)

        ghost = ARCH_DOC.replace("| `crates/d` | Delta app. | every crate above |",
                                 "| `crates/d` | Delta app. | every crate above |\n| `crates/ghost` | Ghost. | nothing |")
        (root / "docs" / "ARCHITECTURE.md").write_text(ghost, encoding="utf-8")
        errors = architecture.check_repository(root)
        joined = "\n".join(errors)
        self.assertIn("ghost: owner row path 'crates/ghost' is not a workspace member", joined)

    def test_owner_path_must_match_member_path(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        root = Path(temp.name)
        (root / "Cargo.toml").write_text(
            '[workspace]\nresolver = "3"\nmembers = ["crates/a"]\n', encoding="utf-8"
        )
        (root / "docs").mkdir()
        (root / "docs" / "ARCHITECTURE.md").write_text(
            "# Architecture\n\n## Layout and owners\n\n| Folder | Job | May depend on |\n|---|---|---|\n"
            "| `crates/nested/a` | A. | nothing |\n",
            encoding="utf-8",
        )
        write_crate(root, "a")
        errors = architecture.check_repository(root)
        self.assertIn("a: owner table path 'crates/nested/a' does not match member path 'crates/a'", errors)


class ManifestResolverTests(RepoCase):
    def test_allowed_and_disallowed_normal_dependency(self):
        root = self.repo(manifests={"b": '[dependencies]\na = { path = "../a" }\n'})
        self.assertEqual(architecture.check_repository(root), [])

        root = self.repo(manifests={"a": '[dependencies]\nb = { path = "../b" }\n'})
        self.assert_error(root, "a: internal normal dependency on b via 'b' is not allowed", "may depend on: none")

    def test_dev_dependency_is_checked(self):
        root = self.repo(manifests={"b": '[dev-dependencies]\na = { path = "../a" }\n'})
        self.assertEqual(architecture.check_repository(root), [])

        root = self.repo(manifests={"a": '[dev-dependencies]\nb = { path = "../b" }\n'})
        self.assert_error(root, "a: internal dev dependency on b via 'b' is not allowed")

    def test_build_dependency_is_checked(self):
        root = self.repo(manifests={"b": '[build-dependencies]\na = { path = "../a" }\n'})
        self.assertEqual(architecture.check_repository(root), [])

        root = self.repo(manifests={"a": '[build-dependencies]\nb = { path = "../b" }\n'})
        self.assert_error(root, "a: internal build dependency on b via 'b' is not allowed")

    def test_target_specific_dependencies_are_checked(self):
        root = self.repo(manifests={"b": '[target.\'cfg(windows)\'.dependencies]\na = { path = "../a" }\n'})
        self.assertEqual(architecture.check_repository(root), [])

        root = self.repo(manifests={"a": '[target.\'cfg(unix)\'.dependencies]\nc = { path = "../c" }\n'})
        errors = self.assert_error(root, "internal normal dependency on c via 'c'", "target 'cfg(unix)'")
        self.assertEqual(len(errors), 1)

    def test_target_dev_and_build_dependencies_are_checked(self):
        root = self.repo(
            manifests={
                "b": '[target.\'cfg(unix)\'.dev-dependencies]\na = { path = "../a" }\n'
                     '[target.\'cfg(windows)\'.build-dependencies]\na = { path = "../a" }\n'
            }
        )
        self.assertEqual(architecture.check_repository(root), [])

        root = self.repo(
            manifests={
                "a": '[target.\'cfg(unix)\'.dev-dependencies]\nc = { path = "../c" }\n'
                     '[target.\'cfg(windows)\'.build-dependencies]\nd = { path = "../d" }\n'
            }
        )
        errors = self.assert_error(root, "internal dev dependency on c", "internal build dependency on d")
        self.assertEqual(len(errors), 2)

    def test_renamed_dependency_uses_package_name(self):
        root = self.repo(manifests={"b": '[dependencies]\ncore_alias = { package = "a", path = "../a" }\n'})
        self.assertEqual(architecture.check_repository(root), [])

        # An alias that looks like a crate name is not internal when its package is external.
        root = self.repo(manifests={"a": '[dependencies]\nb = { package = "serde", version = "1" }\n'})
        self.assertEqual(architecture.check_repository(root), [])

        root = self.repo(manifests={"a": '[dependencies]\nrenamed = { package = "b", path = "../b" }\n'})
        self.assert_error(root, "internal normal dependency on b via 'renamed' is not allowed")

        root = self.repo(manifests={"b": '[dependencies]\na = { package = "c", path = "../c" }\n'})
        self.assert_error(root, "internal normal dependency on c via 'a' is not allowed")

    def test_path_dependency_without_package_reads_target_manifest_name(self):
        root = self.repo(manifests={"a": '[dependencies]\nodd_alias = { path = "../b" }\n'})
        self.assert_error(root, "internal normal dependency on b via 'odd_alias' is not allowed")

    def test_workspace_inherited_dependency_resolves_aliases_to_member(self):
        root_extra = (
            "[workspace.dependencies]\n"
            'serde = "1.0"\n'
            'core_alias = { package = "a", path = "crates/a" }\n'
            'b_alias = { package = "b", path = "crates/b" }\n'
        )
        root = self.repo(
            root_extra=root_extra,
            manifests={"b": '[dependencies]\ncore_alias = { workspace = true }\nserde = { workspace = true }\n'},
        )
        self.assertEqual(architecture.check_repository(root), [])

        root = self.repo(
            root_extra=root_extra,
            manifests={"a": '[dependencies]\ncore_alias = { workspace = true }\n'},
        )
        self.assert_error(root, "a: self-dependency via 'core_alias' (normal) is not allowed")

        root = self.repo(
            root_extra=root_extra,
            manifests={"a": '[dependencies]\nb_alias = { workspace = true }\n'},
        )
        self.assert_error(root, "a: internal normal dependency on b via 'b_alias' is not allowed")

    def test_workspace_inherited_missing_key_is_an_error(self):
        root = self.repo(manifests={"a": '[dependencies]\nmissing = { workspace = true }\n'})
        with self.assertRaisesRegex(architecture.ArchitectureError, "has no 'missing'"):
            architecture.check_repository(root)

    def test_optional_internal_dependency_is_still_checked(self):
        root = self.repo(manifests={"a": '[dependencies]\nb = { path = "../b", optional = true }\n'})
        self.assert_error(root, "a: internal normal dependency on b via 'b' is not allowed")

    def test_package_and_path_name_mismatch_is_an_error(self):
        root = self.repo(manifests={"a": '[dependencies]\nx = { package = "c", path = "../b" }\n'})
        with self.assertRaisesRegex(architecture.ArchitectureError, "does not match"):
            architecture.check_repository(root)

    def test_duplicate_workspace_crate_name_is_an_error(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        root = Path(temp.name)
        (root / "Cargo.toml").write_text(
            '[workspace]\nresolver = "3"\nmembers = ["crates/a", "crates/b"]\n', encoding="utf-8"
        )
        (root / "docs").mkdir()
        (root / "docs" / "ARCHITECTURE.md").write_text(
            "# Architecture\n\n## Layout and owners\n\n| Folder | Job | May depend on |\n|---|---|---|\n"
            "| `crates/a` | A. | nothing |\n", encoding="utf-8"
        )
        write_crate(root, "a")
        write_crate(root, "b")
        (root / "crates" / "b" / "Cargo.toml").write_text(
            '[package]\nname = "a"\nversion = "0.1.0"\n', encoding="utf-8"
        )
        with self.assertRaisesRegex(architecture.ArchitectureError, "duplicate workspace crate 'a'"):
            architecture.load_workspace(root)

    def test_workspace_member_glob_and_exclude(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        root = Path(temp.name)
        (root / "Cargo.toml").write_text(
            '[workspace]\nresolver = "3"\nmembers = ["crates/*"]\nexclude = ["crates/ignored"]\n',
            encoding="utf-8",
        )
        for name in ("a", "ignored"):
            write_crate(root, name)
        workspace = architecture.load_workspace(root)
        self.assertEqual(set(workspace.crates), {"a"})

    def test_extra_internal_edges_allow_only_listed_kinds(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        root = Path(temp.name)
        (root / "Cargo.toml").write_text(
            '[workspace]\nresolver = "3"\nmembers = ["crates/osu-core", "crates/osu-judge", "crates/osu-library", "crates/osu-replay"]\n',
            encoding="utf-8",
        )
        (root / "docs").mkdir()
        (root / "docs" / "ARCHITECTURE.md").write_text(
            "# Architecture\n\n## Layout and owners\n\n| Folder | Job | May depend on |\n|---|---|---|\n"
            "| `crates/osu-core` | Core. | nothing |\n"
            "| `crates/osu-judge` | Judge. | `osu-core` |\n"
            "| `crates/osu-library` | Library. | `osu-core` |\n"
            "| `crates/osu-replay` | Replay. | `osu-judge` |\n",
            encoding="utf-8",
        )
        for name in ("osu-core", "osu-judge", "osu-library"):
            write_crate(root, name)
        write_crate(
            root,
            "osu-replay",
            '[dependencies]\nosu-judge = { path = "../osu-judge" }\n'
            '[dev-dependencies]\nosu-core = { path = "../osu-core" }\n'
            'osu-library = { path = "../osu-library" }\n',
        )
        self.assertEqual(architecture.check_repository(root), [])

        write_crate(
            root,
            "osu-replay",
            '[dependencies]\nosu-judge = { path = "../osu-judge" }\nosu-core = { path = "../osu-core" }\n'
            '[dev-dependencies]\nosu-library = { path = "../osu-library" }\n',
        )
        self.assert_error(root, "osu-replay: internal normal dependency on osu-core via 'osu-core' is not allowed")


class MapTests(RepoCase):
    def test_map_lists_edges_dev_rows_renames_and_test_binaries(self):
        root = self.repo(
            manifests={
                "b": '[dependencies]\na_alias = { package = "a", path = "../a" }\n',
                "c": '[dependencies]\na = { path = "../a" }\n[dev-dependencies]\nb = { path = "../b" }\n',
            }
        )
        tests = root / "crates" / "b" / "tests"
        (tests / "it").mkdir(parents=True)
        (tests / "it" / "main.rs").write_text("// it\n", encoding="utf-8")
        (tests / "quick.rs").write_text("// quick\n", encoding="utf-8")
        (tests / "common").mkdir()
        (tests / "common" / "mod.rs").write_text("// helper, not a binary\n", encoding="utf-8")
        write_crate(
            root,
            "a",
            '[[test]]\nname = "custom_target"\npath = "tests/custom.rs"\n',
        )
        extra = root / "crates" / "a" / "tests"
        extra.mkdir()
        (extra / "custom.rs").write_text("// custom\n", encoding="utf-8")
        (extra / "auto.rs").write_text("// auto\n", encoding="utf-8")

        text = architecture.render_map(root)
        self.assertIn("| `b` | `a_alias -> a` | — | `it`, `quick` | [b.md](b.md) |", text)
        self.assertIn("| `c` | `a` | dev: `b` | — | [c.md](c.md) |", text)
        self.assertIn("| `a` | — | — | `auto`, `custom`, `custom_target` | [a.md](a.md) |", text)
        self.assertNotIn("common", text)
        self.assertIn("3 internal dependency declarations", text)

    def test_map_labels_target_specific_and_build_edges(self):
        root = self.repo(
            manifests={
                "d": '[target.\'cfg(windows)\'.dependencies]\na = { path = "../a" }\n'
                     '[build-dependencies]\nb = { path = "../b" }\n'
            }
        )
        text = architecture.render_map(root)
        self.assertIn("| `d` | `a [cfg(windows)]` | build: `b` | — | [d.md](d.md) |", text)


class RepositoryTests(unittest.TestCase):
    def test_current_repository_passes(self):
        self.assertEqual(architecture.check_repository(ROOT), [])

    def test_committed_map_is_current(self):
        expected = architecture.render_map(ROOT)
        actual = (ROOT / architecture.MAP_PATH).read_text(encoding="utf-8")
        self.assertEqual(actual, expected, "run python3 -I tools/check/architecture.py --write-map")

    def test_every_crate_has_a_guide_and_readme_link(self):
        workspace = architecture.load_workspace(ROOT)
        readme = (ROOT / "docs" / "architecture" / "README.md").read_text(encoding="utf-8")
        for name in workspace.crates:
            guide = ROOT / "docs" / "architecture" / f"{name}.md"
            self.assertTrue(guide.is_file(), f"missing {guide}")
            self.assertIn(f"{name}.md", readme)
            text = guide.read_text(encoding="utf-8")
            for heading in ("**Owns.**", "**Invariants.**", "**Upstream files.**", "**Tests.**", "**Pitfalls.**"):
                self.assertIn(heading, text, f"{name}.md lacks {heading}")

    def test_cli_ok_and_map_commands(self):
        out = io.StringIO()
        err = io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = architecture.main([])
        self.assertEqual(code, 0, err.getvalue())
        self.assertIn("architecture: ok", out.getvalue())
        self.assertIn("16 crates", out.getvalue())

        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = architecture.main(["--map"])
        self.assertEqual(code, 0)
        self.assertEqual(out.getvalue(), architecture.render_map(ROOT))

        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = architecture.main(["--check-map"])
        self.assertEqual(code, 0)
        self.assertIn("is current", out.getvalue())


if __name__ == "__main__":
    unittest.main()
