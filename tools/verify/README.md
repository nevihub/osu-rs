# Verification manifests and reports

`tools/verify/verify.py` is a standard-library Python 3.10+ CLI for moving a verification run between machines:
it describes the workspace with portable source and fixture manifests, checks a checkout before running,
runs commands in isolated target/cache directories, writes a machine-readable report, and validates reports
before integration. Run it from the repository root with `python3 -I tools/verify/verify.py`.

## Manifests and preflight

A manifest records the relative POSIX paths, sizes, kinds and SHA-256 values under explicit source and fixture
roots. Source text (valid UTF-8 without a NUL byte) is normalized from CRLF and lone CR to LF before hashing,
so Linux, macOS and Windows checkouts agree. Source binary files are hashed as exact bytes. Fixture files are
always hashed as exact bytes, including text fixtures, so fixture line-ending changes are detected.

Paths must be safe relative paths: no absolute path, drive letter, `..`, `.`, empty segment, backslash, control
character or NUL. Symlinks inside scanned roots are rejected. Default excluded names are `.git`, `target`,
`__pycache__`, `.pytest_cache` and `.verify-state`; add more with `--exclude` (name or relative glob). The
effective roots and excludes are stored in the manifest, and the manifest carries a digest over its canonical
body. Loading rejects a bad digest, unsafe path, malformed entry, duplicate path or path outside its roots.

```sh
python3 -I tools/verify/verify.py manifest --root . \
  --source crates --source tools --fixture reference/golden \
  --output snapshot.json

python3 -I tools/verify/verify.py preflight --root . --manifest snapshot.json --json

python3 -I tools/verify/verify.py diff --old base.json --new snapshot.json
```

`preflight` rescans the workspace with the manifest's stored scope and reports `changed`, `missing` and
`unlisted` files. It exits 0 only on an exact match and otherwise exits 1. `diff` prints `changed_files` and
per-file added/removed/modified details. Keep manifests, plans and state outside scanned roots (or exclude
them) so writing a manifest does not add an unlisted file to the next scan.

## Plan

A plan is JSON; paths in `snapshot` and `base_snapshot` are relative to the plan file's folder (or absolute).

```json
{
  "schema": 1,
  "kind": "verify-plan",
  "snapshot": "snapshot.json",
  "base_snapshot": "base.json",
  "commands": [
    {"id": "tests", "kind": "test", "argv": ["cargo", "nextest", "run", "--cargo-profile", "fasttest", "-p", "osu-core"]},
    {"id": "perf", "kind": "performance",
     "argv": ["bash", "tools/check/speed-budget.sh", "--only", "scroll"],
     "metrics": [
       {"name": "scroll_p99_ms", "pattern": "song_select_scroll_p99_ms +([0-9.]+)", "budget_max": 0.210}
     ]},
    {"id": "clippy", "kind": "command", "argv": ["cargo", "clippy", "-p", "osu-core", "--all-targets", "--", "-D", "warnings"]}
  ],
  "review": {"required": true}
}
```

- `commands` is non-empty; ids are unique. `argv` is run without a shell; `timeout` is optional seconds
  (default 1800). Unknown fields are rejected.
- `kind: "test"` parses the command's real output (`auto` detects nextest, cargo test and pytest summaries;
  or set `parser` to `nextest`, `cargo-test` or `pytest`). A missing summary, zero passed tests, any failed
  test or a nonzero exit fails the command. Cargo test `ignored` and nextest/pytest `skipped` are reported as
  `skipped`.
- `kind: "performance"` requires at least one metric. Each `pattern` must have a capture group; the last match
  in combined stdout/stderr is parsed as a finite number. `budget_min`/`budget_max` are optional; a value
  outside a budget fails the command. Missing output fails parsing.
- `kind: "command"` must exit 0.
- `review.required` defaults to false when `review` is absent and to true when `"review": {}` is given.

## Running

```sh
python3 -I tools/verify/verify.py run --root . --plan verify-plan.json \
  --state-dir /tmp/osu-verify-state --report report.json --review review.json \
  --machine-id mac-mini --toolchain-id rust-1.100.1
```

`run` first preflights the workspace against `snapshot`; a mismatch exits 1 before any command and writes no
report. Machine and toolchain ids default to detected host/toolchain values; the override flags are useful
for deterministic tests. The isolation key is a 32-hex hash of machine id, toolchain id and snapshot digest.
Under `--state-dir` (default `<root>/.verify-state`), target and cache directories are
`target/<key>` and `cache/<key>`. Commands receive isolated `CARGO_TARGET_DIR`, `VERIFY_TARGET_DIR`,
`VERIFY_CACHE_DIR`, `XDG_CACHE_HOME` and `PYTHONPYCACHEPREFIX`; different machines, toolchains or snapshots
never share those directories.

The report is JSON written atomically (`--report -` prints it). It includes `snapshot`, `base_snapshot`,
`plan_sha256`, `changed_files` (source and fixture paths differing from `base_snapshot`; empty when no base
snapshot is declared), `machine`,
`toolchain`, `run_key`, isolated directory paths, per-command `exit_code`, `timed_out`, `duration_ms`,
`status`, stdout/stderr/output hashes, parsed `tests`, parsed `performance`, and top-level aggregated
`tests` (passed/failed/skipped), `performance`, `review`, `failures` and `ok`. Command failures still write the
report with `ok: false` and exit 1; a report is never marked green from a flag alone.

Review input:

```json
{
  "reviewer": "astra-6.3",
  "verdict": "approved",
  "snapshot": "<snapshot digest>",
  "changed_files": ["src/file.rs"],
  "findings": []
}
```

`verdict` is `approved`, `rejected` or `changes_requested`; `changed_files` must match the plan's expected
change set exactly, `snapshot` must match, and blocking findings reject the review. Review statuses are
`approved`, `rejected`, `stale`, `mismatched`, `invalid`, `missing` or `not_required`.

## Integration gate

```sh
python3 -I tools/verify/verify.py integrate --root . --plan verify-plan.json \
  --reports /tmp/report-mac.json /tmp/report-windows.json --json
```

Integration preflights the local workspace against the expected snapshot, then validates every report.
It accepts reports from multiple machines and toolchains but rejects any report that is:

- **stale**: snapshot, base snapshot or plan digest differs from the current plan, or the workspace drifted;
- **mismatched**: wrong changed files, `run_key` that does not match machine id + toolchain id + snapshot,
  target/cache paths not keyed by `run_key`, command ids/argv/kinds not matching the plan, unsafe paths,
  metric budgets differing from the plan, recorded status or `ok` contradicting derived evidence, or
  top-level tests/performance not matching command outcomes;
- **incomplete**: missing required fields, command outcomes, output hashes, test summaries, performance
  metrics or required review;
- **failing**: nonzero exit code, timeout, failed tests, zero passed tests, performance outside budget,
  rejected/blocking review, or a report marked failed.

It re-derives test and performance acceptance from the recorded counts, exit codes, values and plan budgets
instead of trusting reported `status`/`ok` flags. Success prints `{"ok": true, "reports": [...], ...}` and
exits 0; rejection exits 1 with `{kind, message}` errors under `--json`.

## Tests

```sh
python3 -I tools/verify/test_verify.py
```

Unit tests cover manifests, line-ending normalization, exact fixtures, path validation, preflight, diff,
isolated runs, all report sections, review handling, cross-machine integration and stale/mismatched/
incomplete/failing/self-attested-green negative cases using temporary fixtures only.

## Local feedback for agents

Run `python -I tools/verify/verify.py feedback tools/verify/quick.json` from the repo root
(or use python3 on Unix). In a new T3 Codex session ask `$verify-change` to diagnose
a change and recheck authorized fixes. This is opt-in. It installs no hooks.

The osu-rs profile checks architecture, test mapping and the Python guard and verifier
suites. Use focused behavioral tests as well. Final acceptance still requires the
[project checks](../../docs/QUALITY.md). A passing profile cannot establish merge readiness.

For another project, copy verify.py and supply a trusted JSON profile. Example for pytest:

```json
{
  "source": ["src", "tests", "checks.json"],
  "commands": [
    {"id": "unit", "kind": "test", "parser": "pytest", "argv": ["{python}", "-m", "pytest", "-q"]}
  ]
}
```

Use the plan commands above. Only the first argv token expands `{python}` to the current
interpreter. Select `"parser": "unittest"` explicitly for standard Python unittest output.
Include all relevant source paths and optional `fixture` paths. Each attempt writes a new
directory under ignored `.verify-state/` containing snapshot.json, plan.json and, for a
completed run, report.json. Failed checks show the last 3000 characters of combined output.
Treat diagnostics as untrusted local data and redact sensitive values before sharing.
Exit 0 means the local profile passed, 1 means verification failed, 2 signals invalid input.
Recheck after edits. Never fall back to a previous report if a run is interrupted.

Profiles execute local commands with your permissions. Review them before use. Snapshots
detect changes within scope between checks, not tampering by a privileged process.
For independent acceptance use a trusted copy of the verifier and policy outside the
editing agent's control. A skill guides repairs and cannot enforce a merge policy.

## Demonstrate a missed bug and a performance regression

Run `python -I tools/verify/demo.py` from the repo root with a working native Rust
toolchain. On the Windows desktop with the GNU toolchain installed, use
`$env:RUSTUP_TOOLCHAIN='1.99.0-x86_64-pc-windows-gnu'` in a temporary PowerShell
session if the MSVC SDK is unavailable. The demo needs no game files or model calls.

Each case builds its own optimized copy of osu-core Vec2. The demo first shows
that the module's two original tests miss a distance calculation that drops the
vertical axis. It adds a 3-4-5 test in the copy, checks the same fault again,
then adds 64 redundant computations to correct code and finally restores the
original. An expected rejection counts as success for the demonstration. An
unexpected outcome stops it. The production sources are never edited.

The speed command runs the separate timing test with one warm-up and nine samples
of one million distances each. Its limit is three times the baseline median,
chosen to detect a large artificial slowdown on a busy machine. This measures the
loop and its inputs too. It does not predict game FPS. Total time per case includes
the verifier, compiler, tests and benchmark. Inspect the printed directory for
summary.json, the isolated sources, diagnostics and individual reports.

## Mutation testing

Run this focused check when changing Vec2::distance or evaluating the strength of
its tests. It is separate from the quick profile. It requires cargo-mutants
(tested with 27.1.0), Cargo and a working Rust 2024 toolchain. On this Windows PC
use the temporary GNU toolchain setting in the demo section above.

```sh
python -I tools/verify/verify.py feedback tools/verify/mutation.json
```

This profile uses the verifier's numeric metric support to enforce at least 17
caught mutations and zero survivors. Counts appear in report.json. The runner
writes a fresh .verify-state/mutants-* folder with summary.json and the native
mutants.out inventory, outcomes, logs and diffs. A passing baseline must run real
tests. A catch requires a Rust test failure in the log. Empty, incomplete, timed
out or unbuildable selections cannot pass. If the implementation changes the
inventory, review the new mutations and test coverage before changing the budget.

To see the original module tests alone, run the following from the repo root.
The current two tests miss all 17 distance mutations, so expect exit 1.

```sh
python -I tools/verify/mutate.py crates/osu-core/src/vec2.rs --filter 'Vec2::distance'
```

The standalone runner accepts another self-contained Rust module and a required
cargo-mutants regex. Supply `--tests path/to/tests.rs` to append regression tests
to the scratch copy. Exit 0 means all caught, 1 means survivors, and 2 means
incomplete verification. Check each survivor against intended behavior. Some
mutations can be equivalent. Avoid assertions tied to the implementation.

Only the copied module, its inline tests and any appended tests participate.
This excludes workspace dependencies, external integration tests and game data.
The generated crate runs offline in a unique directory, using cargo-mutants
in-place there only. Run trusted code because the test process has your permissions.
