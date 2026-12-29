#!/usr/bin/env python3
"""Architecture guard: workspace ownership and allowed internal dependency edges.

    python3 -I tools/check/architecture.py              # check owners and dependency edges
    python3 -I tools/check/architecture.py --map        # print the generated dependency/test map
    python3 -I tools/check/architecture.py --write-map  # regenerate docs/architecture/MAP.md
    python3 -I tools/check/architecture.py --check-map  # fail if docs/architecture/MAP.md is stale

Owners and allowed edges come from the `Layout and owners` table in `docs/ARCHITECTURE.md`.
Manifests are read with the Python standard library (`tomllib`): renamed (`package = ...`),
workspace-inherited (`workspace = true`), target-specific, dev and build dependencies are all
resolved to their real package name, without running cargo or reading the network.
"""
from __future__ import annotations

import argparse
import fnmatch
import re
import sys
import tomllib
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
ARCHITECTURE_DOC = Path("docs/ARCHITECTURE.md")
MAP_PATH = Path("docs/architecture/MAP.md")

# Test-only edges documented under Layout and owners. Listing them in the table
# would allow those dependencies in production as well.
EXTRA_INTERNAL_EDGES: dict[tuple[str, str], frozenset[str]] = {
    # Test-only dependencies: lazer_osr decodes maps with osu-core, lazer_store reads lazer scores
    # through osu-library; the library itself depends only on osu-judge.
    ("osu-replay", "osu-core"): frozenset({"dev"}),
    ("osu-replay", "osu-library"): frozenset({"dev"}),
}

_SECTIONS = (
    ("normal", ("dependencies",)),
    ("dev", ("dev-dependencies", "dev_dependencies")),
    ("build", ("build-dependencies", "build_dependencies")),
)


class ArchitectureError(ValueError):
    """A malformed manifest, workspace or architecture document."""


@dataclass(frozen=True)
class Dependency:
    name: str
    alias: str
    kind: str  # normal | dev | build
    target: str | None = None
    optional: bool = False
    workspace: bool = False
    path: str | None = None


@dataclass(frozen=True)
class Crate:
    name: str
    rel_dir: str
    manifest: Path
    dependencies: tuple[Dependency, ...]
    test_binaries: tuple[str, ...]


@dataclass(frozen=True)
class Workspace:
    root: Path
    crates: dict[str, Crate]


@dataclass(frozen=True)
class Owner:
    crate: str
    rel_dir: str
    job: str
    may_depend_on: str
    allowed_internal: frozenset[str]


def _rel(root: Path, path: Path) -> str:
    try:
        return path.resolve().relative_to(root).as_posix()
    except ValueError:
        return path.as_posix()


def _load_toml(path: Path, cache: dict[Path, dict] | None = None) -> dict:
    key = path.resolve()
    if cache is not None and key in cache:
        return cache[key]
    try:
        with path.open("rb") as f:
            data = tomllib.load(f)
    except FileNotFoundError:
        raise ArchitectureError(f"missing manifest: {path}") from None
    except OSError as e:
        raise ArchitectureError(f"cannot read {path}: {e}") from None
    except tomllib.TOMLDecodeError as e:
        raise ArchitectureError(f"{path}: invalid TOML: {e}") from None
    if cache is not None:
        cache[key] = data
    return data


def _member_dirs(root: Path, root_data: dict) -> list[Path]:
    workspace = root_data.get("workspace")
    if not isinstance(workspace, dict):
        raise ArchitectureError(f"{root / 'Cargo.toml'}: no [workspace] table")
    members = workspace.get("members", [])
    excludes = workspace.get("exclude", [])
    if not isinstance(members, list) or not all(isinstance(m, str) for m in members):
        raise ArchitectureError(f"{root / 'Cargo.toml'}: [workspace].members must be a list of strings")
    if not isinstance(excludes, list) or not all(isinstance(e, str) for e in excludes):
        raise ArchitectureError(f"{root / 'Cargo.toml'}: [workspace].exclude must be a list of strings")

    def is_excluded(rel: str) -> bool:
        return any(fnmatch.fnmatch(rel, pattern.rstrip("/")) or fnmatch.fnmatch(rel, pattern.rstrip("/") + "/*") for pattern in excludes)

    found: list[Path] = []
    seen: set[Path] = set()
    for pattern in members:
        if any(ch in pattern for ch in "*?["):
            paths = sorted(root.glob(pattern))
        else:
            paths = [root / pattern]
        for path in paths:
            if not path.is_dir():
                raise ArchitectureError(f"{root / 'Cargo.toml'}: workspace member {pattern!r} is not a directory: {path}")
            rel = _rel(root, path)
            if is_excluded(rel):
                continue
            canon = path.resolve()
            if canon not in seen:
                seen.add(canon)
                found.append(path)
    if isinstance(root_data.get("package"), dict) and root not in seen:
        found.append(root)
    if not found:
        raise ArchitectureError(f"{root / 'Cargo.toml'}: workspace has no members")
    return found


def _iter_dependencies(data: dict):
    def emit(scope: dict, target: str | None):
        for kind, keys in _SECTIONS:
            for key in keys:
                table = scope.get(key)
                if isinstance(table, dict):
                    for alias, spec in table.items():
                        yield kind, target, alias, spec
                    break

    yield from emit(data, None)
    targets = data.get("target")
    if isinstance(targets, dict):
        for target_key in sorted(targets):
            scope = targets[target_key]
            if isinstance(scope, dict):
                yield from emit(scope, str(target_key))


def _parse_dependency(
    *,
    root: Path,
    crate_dir: Path,
    manifest: Path,
    key: str,
    spec,
    kind: str,
    target: str | None,
    workspace_deps: dict,
    cache: dict[Path, dict],
) -> Dependency:
    where = f"{_rel(root, manifest)} [{kind}{' ' + target if target else ''}] dependency {key!r}"
    if not isinstance(spec, (str, dict)):
        raise ArchitectureError(f"{where}: expected a version string or a table")

    inherited = isinstance(spec, dict) and spec.get("workspace") is True
    if inherited:
        if key not in workspace_deps:
            raise ArchitectureError(f"{where}: workspace = true, but [workspace.dependencies] has no {key!r}")
        base = workspace_deps[key]
        base_dir = root
        member_spec = spec
    else:
        base = spec
        base_dir = crate_dir
        member_spec = spec if isinstance(spec, dict) else {}

    if isinstance(base, str):
        base_spec = {"version": base}
    elif isinstance(base, dict):
        base_spec = base
    else:
        raise ArchitectureError(f"{where}: expected a version string or a table")

    package = base_spec.get("package")
    if package is not None and not isinstance(package, str):
        raise ArchitectureError(f"{where}: package must be a string")
    path_value = base_spec.get("path")
    if path_value is not None and not isinstance(path_value, str):
        raise ArchitectureError(f"{where}: path must be a string")

    path_name = None
    if path_value is not None:
        dep_manifest = base_dir / path_value / "Cargo.toml"
        if dep_manifest.is_file():
            dep_data = _load_toml(dep_manifest, cache)
            dep_pkg = dep_data.get("package")
            if isinstance(dep_pkg, dict) and isinstance(dep_pkg.get("name"), str):
                path_name = dep_pkg["name"]

    if package is None:
        package = path_name or key
    elif path_name is not None and path_name != package:
        raise ArchitectureError(f"{where}: package {package!r} does not match {path_name!r} at path {path_value!r}")

    optional = bool(member_spec.get("optional", False)) or (inherited and bool(base_spec.get("optional", False)))
    return Dependency(
        name=package,
        alias=key,
        kind=kind,
        target=target,
        optional=optional,
        workspace=inherited,
        path=path_value if isinstance(path_value, str) else None,
    )


def _test_binaries(crate_dir: Path, data: dict) -> tuple[str, ...]:
    names: set[str] = set()
    pkg = data.get("package") if isinstance(data.get("package"), dict) else {}
    autotests = pkg.get("autotests", True)
    if autotests:
        tests_dir = crate_dir / "tests"
        if tests_dir.is_dir():
            for entry in sorted(tests_dir.iterdir()):
                if entry.is_file() and entry.suffix == ".rs":
                    names.add(entry.stem)
                elif entry.is_dir() and (entry / "main.rs").is_file():
                    names.add(entry.name)
    explicit = data.get("test")
    if isinstance(explicit, list):
        for target in explicit:
            if not isinstance(target, dict) or target.get("test") is False:
                continue
            name = target.get("name")
            if not isinstance(name, str) and isinstance(target.get("path"), str):
                name = Path(target["path"]).stem
            if isinstance(name, str) and name:
                names.add(name)
    return tuple(sorted(names))


def load_workspace(root: Path = ROOT) -> Workspace:
    root = Path(root).resolve()
    cache: dict[Path, dict] = {}
    root_manifest = root / "Cargo.toml"
    root_data = _load_toml(root_manifest, cache)
    members = _member_dirs(root, root_data)

    loaded: dict[str, tuple[Path, Path, dict]] = {}
    for directory in members:
        manifest = directory / "Cargo.toml"
        data = _load_toml(manifest, cache)
        package = data.get("package")
        if not isinstance(package, dict) or not isinstance(package.get("name"), str):
            raise ArchitectureError(f"{_rel(root, manifest)}: missing [package] name")
        name = package["name"]
        if name in loaded:
            raise ArchitectureError(f"duplicate workspace crate {name!r}: {_rel(root, loaded[name][0])} and {_rel(root, manifest)}")
        loaded[name] = (manifest, directory, data)

    workspace_table = root_data.get("workspace") if isinstance(root_data.get("workspace"), dict) else {}
    workspace_deps = workspace_table.get("dependencies") if isinstance(workspace_table.get("dependencies"), dict) else {}

    crates: dict[str, Crate] = {}
    for name, (manifest, directory, data) in loaded.items():
        dependencies = tuple(
            _parse_dependency(
                root=root,
                crate_dir=directory,
                manifest=manifest,
                key=alias,
                spec=spec,
                kind=kind,
                target=target,
                workspace_deps=workspace_deps,
                cache=cache,
            )
            for kind, target, alias, spec in _iter_dependencies(data)
        )
        crates[name] = Crate(
            name=name,
            rel_dir=_rel(root, directory),
            manifest=manifest,
            dependencies=dependencies,
            test_binaries=_test_binaries(directory, data),
        )
    return Workspace(root=root, crates=crates)


def parse_owners(text: str, member_names: set[str] | None = None) -> dict[str, Owner]:
    lines = text.splitlines()
    start = None
    for i, line in enumerate(lines):
        if line.strip().lower() == "## layout and owners":
            start = i + 1
            break
    if start is None:
        raise ArchitectureError("docs/ARCHITECTURE.md has no '## Layout and owners' section")

    rows: list[tuple[str, str, str]] = []
    for line in lines[start:]:
        stripped = line.strip()
        if stripped.startswith("## "):
            break
        if not stripped.startswith("|"):
            continue
        cells = [cell.strip() for cell in stripped.strip("|").split("|")]
        if len(cells) < 3:
            continue
        if cells[0].lower() == "folder" or set(cells[0]) <= set("-: "):
            continue
        rows.append((cells[0], cells[1], cells[2]))

    owners: dict[str, Owner] = {}
    crates_above: list[str] = []
    for folder_cell, job, may_depend_on in rows:
        match = re.search(r"`([^`]+)`", folder_cell)
        folder = (match.group(1) if match else folder_cell).strip().strip("/")
        if not folder.startswith("crates/"):
            continue
        crate = folder.rsplit("/", 1)[-1]
        if crate in owners:
            raise ArchitectureError(f"docs/ARCHITECTURE.md: duplicate owner row for crate {crate!r}")
        allowed: set[str] = set()
        if "every crate above" in may_depend_on.lower():
            allowed.update(crates_above)
        for token in re.findall(r"`([^`]+)`", may_depend_on):
            if member_names is None or token in member_names:
                allowed.add(token)
        allowed.discard(crate)
        owners[crate] = Owner(
            crate=crate,
            rel_dir=folder,
            job=job,
            may_depend_on=may_depend_on,
            allowed_internal=frozenset(allowed),
        )
        crates_above.append(crate)
    return owners


def check_workspace(
    workspace: Workspace,
    owners: dict[str, Owner],
    extras: dict[tuple[str, str], frozenset[str]] = EXTRA_INTERNAL_EDGES,
) -> list[str]:
    errors: list[str] = []
    members = set(workspace.crates)
    for name in sorted(members):
        crate = workspace.crates[name]
        owner = owners.get(name)
        if owner is None:
            errors.append(f"{name}: workspace member {crate.rel_dir} has no row in docs/ARCHITECTURE.md 'Layout and owners'")
            continue
        if owner.rel_dir != crate.rel_dir:
            errors.append(f"{name}: owner table path {owner.rel_dir!r} does not match member path {crate.rel_dir!r}")
        allowed = ", ".join(sorted(owner.allowed_internal)) or "none"
        for dep in crate.dependencies:
            if dep.name not in members:
                continue
            target = f" target {dep.target!r}" if dep.target else ""
            if dep.name == name:
                errors.append(f"{name}: self-dependency via {dep.alias!r} ({dep.kind}{target}) is not allowed")
                continue
            if dep.name in owner.allowed_internal:
                continue
            if dep.kind in extras.get((name, dep.name), ()):
                continue
            errors.append(
                f"{name}: internal {dep.kind} dependency on {dep.name} via {dep.alias!r}{target} is not allowed "
                f"(may depend on: {allowed})"
            )
    for name in sorted(owners):
        if name not in members:
            errors.append(f"{name}: owner row path {owners[name].rel_dir!r} is not a workspace member")
    return errors


def inspect_repository(
    root: Path = ROOT,
    *,
    architecture_doc: Path = ARCHITECTURE_DOC,
    extras: dict[tuple[str, str], frozenset[str]] = EXTRA_INTERNAL_EDGES,
) -> tuple[Workspace, dict[str, Owner], list[str]]:
    root = Path(root).resolve()
    workspace = load_workspace(root)
    doc_path = root / architecture_doc
    try:
        text = doc_path.read_text(encoding="utf-8")
    except OSError as e:
        raise ArchitectureError(f"cannot read {architecture_doc}: {e}") from None
    owners = parse_owners(text, set(workspace.crates))
    return workspace, owners, check_workspace(workspace, owners, extras)


def check_repository(
    root: Path = ROOT,
    *,
    architecture_doc: Path = ARCHITECTURE_DOC,
    extras: dict[tuple[str, str], frozenset[str]] = EXTRA_INTERNAL_EDGES,
) -> list[str]:
    return inspect_repository(root, architecture_doc=architecture_doc, extras=extras)[2]


def _dep_label(dep: Dependency) -> str:
    name = dep.name if dep.alias == dep.name else f"{dep.alias} -> {dep.name}"
    if dep.target:
        name += f" [{dep.target}]"
    return f"`{name}`"


def _dependency_column(crate: Crate, members: set[str], kinds: set[str]) -> str:
    if kinds == {"normal"}:
        entries = []
        seen = set()
        for dep in sorted(crate.dependencies, key=lambda d: (d.target or "", d.alias, d.name)):
            if dep.kind != "normal" or dep.name not in members:
                continue
            key = (dep.target, dep.alias, dep.name)
            if key not in seen:
                seen.add(key)
                entries.append(_dep_label(dep))
        return ", ".join(entries) or "—"
    parts = []
    for kind in ("dev", "build"):
        entries = []
        seen = set()
        for dep in sorted(crate.dependencies, key=lambda d: (d.target or "", d.alias, d.name)):
            if dep.kind != kind or dep.name not in members:
                continue
            key = (dep.target, dep.alias, dep.name)
            if key not in seen:
                seen.add(key)
                entries.append(_dep_label(dep))
        if entries:
            parts.append(f"{kind}: {', '.join(entries)}")
    return "; ".join(parts) or "—"


def render_map(root: Path = ROOT, workspace: Workspace | None = None) -> str:
    root = Path(root).resolve()
    workspace = workspace or load_workspace(root)
    members = set(workspace.crates)
    internal = sum(1 for crate in workspace.crates.values() for dep in crate.dependencies if dep.name in members)
    lines = [
        "# Generated dependency and test map",
        "",
        "Generated from the workspace manifests and each crate's `tests/` folder by",
        "`python3 -I tools/check/architecture.py --map` (`--write-map` rewrites this file). Do not edit by hand.",
        "",
        f"{len(workspace.crates)} crates, {internal} internal dependency declarations. Allowed internal edges are",
        "checked by `python3 -I tools/check/architecture.py` against the owners table in",
        "[ARCHITECTURE.md](../ARCHITECTURE.md#layout-and-owners); see the [architecture README](README.md) for the guide index.",
        "",
        "| Crate | Internal dependencies | Dev / build | Test binaries | Guide |",
        "|---|---|---|---|---|",
    ]
    for name in sorted(workspace.crates):
        crate = workspace.crates[name]
        normal = _dependency_column(crate, members, {"normal"})
        dev_build = _dependency_column(crate, members, {"dev", "build"})
        tests = ", ".join(f"`{test}`" for test in crate.test_binaries) or "—"
        lines.append(f"| `{name}` | {normal} | {dev_build} | {tests} | [{name}.md]({name}.md) |")
    lines += [
        "",
        "Only workspace-internal edges are listed; `Cargo.toml` remains the source for third-party crates.",
        "Test binaries are the integration targets under `tests/` (and any `[[test]]` target). Unit tests live in `src/`.",
        "",
    ]
    return "\n".join(lines)


def _counts(workspace: Workspace) -> tuple[int, int]:
    members = set(workspace.crates)
    internal = sum(1 for crate in workspace.crates.values() for dep in crate.dependencies if dep.name in members)
    return len(workspace.crates), internal


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Check osu-rs crate ownership and allowed internal dependency edges.")
    action = parser.add_mutually_exclusive_group()
    action.add_argument("--map", action="store_true", help="print the generated dependency/test map")
    action.add_argument("--write-map", action="store_true", help=f"write {MAP_PATH.as_posix()}")
    action.add_argument("--check-map", action="store_true", help=f"fail if {MAP_PATH.as_posix()} is stale")
    args = parser.parse_args(argv)

    try:
        if args.map:
            sys.stdout.write(render_map(ROOT))
            return 0
        if args.write_map:
            workspace = load_workspace(ROOT)
            path = ROOT / MAP_PATH
            path.parent.mkdir(parents=True, exist_ok=True)
            with path.open("w", encoding="utf-8", newline="\n") as f:
                f.write(render_map(ROOT, workspace))
            print(f"architecture: wrote {MAP_PATH.as_posix()} ({len(workspace.crates)} crates)")
            return 0
        if args.check_map:
            workspace = load_workspace(ROOT)
            expected = render_map(ROOT, workspace)
            path = ROOT / MAP_PATH
            try:
                actual = path.read_text(encoding="utf-8")
            except OSError as e:
                print(f"architecture: {MAP_PATH.as_posix()} is missing ({e}); run python3 -I tools/check/architecture.py --write-map", file=sys.stderr)
                return 1
            if actual != expected:
                print(f"architecture: {MAP_PATH.as_posix()} is stale; run python3 -I tools/check/architecture.py --write-map", file=sys.stderr)
                return 1
            print(f"architecture: {MAP_PATH.as_posix()} is current")
            return 0
        workspace, _owners, errors = inspect_repository(ROOT)
    except ArchitectureError as e:
        print(f"architecture: error: {e}", file=sys.stderr)
        return 2

    if errors:
        print(f"architecture: {len(errors)} violation(s)", file=sys.stderr)
        for error in errors:
            print(f"  - {error}", file=sys.stderr)
        return 1
    crates, edges = _counts(workspace)
    print(f"architecture: ok — {crates} crates, {edges} internal dependency declarations allowed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
