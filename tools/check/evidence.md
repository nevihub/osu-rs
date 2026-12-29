# Evidence guard

`tools/check/evidence_guard.py` is a stdlib-only Python gate with two modes:

1. a unified-diff gate that blocks evidence-weakening changes until an independent
   reviewer approves the exact diff bytes;
2. a private verification mode that reconciles real nextest test inventory and
   run results with `tools/ci/needs-reference-data.txt` for requested crates.

`tools/check/test_evidence_guard.py` contains positive and negative fixtures.

## Diff gate

```sh
# stdin
git diff --cached --binary | python3 -I tools/check/evidence_guard.py diff --author "$AUTHOR"

# file, JSON report, optional independent review bound to the exact bytes
python3 -I tools/check/evidence_guard.py diff change.diff --author "$AUTHOR" --json
python3 -I tools/check/evidence_guard.py diff change.diff --author "$AUTHOR" --review review.json
```

The optional positional diff path or `--diff PATH` may be `-` (the default).
`--review` is a JSON file; `--author` is required with `--review`. Exit codes:

- `0`: clean diff, or every violation is covered by a valid independent review;
- `1`: blocked (evidence-weakening diff without a valid review, stale/self review,
  or private verification violations);
- `2`: usage error or malformed/missing input (fail closed).

The gate hashes the **exact input bytes** with SHA-256 and binds review to that
hash. Any edit, including whitespace or context, invalidates the review.

### What gets flagged

Violations are matched by path and by changed lines in unified diff hunks:

- `assertion.removed`: removed `assert!`/`assert_eq!`/`assert_ne!`/debug/property/
  pytest/unittest assertions, panic/unreachable failure checks in tests, or
  removed assertion lines in non-test code. Replacing an assertion still shows
  the removed line.
- `assertion.weakened`: added trivial assertions such as `assert!(true)`,
  `assert!(... || true)`, `assert_eq!(x, x)`, Python `assert True`.
- `tolerance.*`: changed, removed, increased, or newly added tolerance/margin/
  epsilon/approx/within/abs-diff comparisons in tests and evidence tools. Numeric
  tolerance increases are also called out as `tolerance.weakened`.
- `skip.*`, `test.cfg_added`: `#[ignore]`, `cfg_attr(..., ignore)`, `skipped!`,
  `OSU_RS_ALLOW_SKIP`, Python/JS test skip decorators, early `return;`, dead
  `if false` branches, and added cfg gates around tests.
- `ci.*`: workflow/runner/merge-check changes, exclusion flags (`--skip`,
  `--exclude`, `--no-run`), `continue-on-error: true`, `if: false`, `|| true`,
  removed test/lint commands, `needs-reference-data.txt` additions/removals and
  malformed entries, `run_tests.py` filter/env changes, and removed checks in
  `tools/orch/check-merge.sh`.
- `fixture.changed`, `lock.changed`: golden/fixture data, `reference/`,
  `**/fixtures/**`, `**/golden/**`, `Cargo.lock`, `*.lock`,
  `tools/differential/fixtures.sha256`, benchmark fixtures.
- `budget.changed`, `budget.increased`, `budget.removed`, `budget.added`:
  `*budget*` paths and numeric `budget`/`margin_pct` (or bloat budget) value
  changes in budget JSON.
- `test.removed`, `test.weakened`: removed test files, test attributes/functions/
  modules, `cfg(test)`, `should_panic`, removed test-helper/evidence lines, and
  generic code removal in test files or inline test hunks.
- `guard.changed`, `evidence_tool.changed`: `evidence_guard.py`,
  `test_evidence_guard.py`, `evidence.md`, `tools/test-support/`,
  `tools/check/test_*.py`, `real-setup.sh`, oracle/comparison tools
  (`tools/ui-compare`, `tools/audio-compare`, `tools/video-compare`,
  `tools/differential`, `tools/lazer-oracle`, crate `check/` scripts, golden
  helpers).
- `test_config.changed`, `test_config.weakened`: `.config/nextest.toml` changes,
  removed wall-clock overrides, added retries or default filters.
- `mode.changed`: mode changes on protected evidence paths.

Any protected path change, even a pure addition, requires independent review.
Unrelated source and documentation edits pass without review.

### Review attestation

`review.json` must be a JSON object with exactly these allowed fields:

```json
{
  "schema": "osu-rs/evidence-review/v1",
  "author": "alice",
  "reviewer": "astra",
  "diff_sha256": "<sha256 of the exact diff bytes>",
  "verdict": "approved",
  "findings": [],
  "notes": "reviewed the exact diff"
}
```

- `schema`, `author`, `reviewer`, `diff_sha256`, and `verdict` are required.
- `verdict` must be `approved`.
- `diff_sha256` must match the exact diff bytes.
- `reviewer` must be independent: it is compared against `--author` and the
  review's `author` after case/whitespace normalization, token overlap, and
  rejection of generic/self aliases. `--author` is required whenever a review is
  supplied.
- Unknown fields are rejected (for example a `"skip": true` field).
- `findings` must be a list of objects; unresolved blockers or `resolved: false`
  findings reject the review.

There is no force, skip, ignore, or self-approval flag, and no environment
variable bypasses the gate. Findings and violations are printed in human output
and in the `--json` report.

## Private verification mode

Use this on a machine that has the private reference data after producing real
nextest JSON files:

```sh
cargo nextest list --locked --cargo-profile fasttest --workspace \
  --message-format json > inventory.json

NEXTEST_EXPERIMENTAL_LIBTEST_JSON=1 cargo nextest run --locked --cargo-profile fasttest \
  --workspace --no-fail-fast --message-format libtest-json-plus > results.jsonl

python3 -I tools/check/evidence_guard.py verify-private \
  --inventory inventory.json --results results.jsonl \
  --crate osu-app --crate osu-lazer --json
```

`--crates osu-app,osu-lazer` is equivalent; at least one `--crate` is required.
`--list` overrides the default `tools/ci/needs-reference-data.txt` (useful with
the checked-in file or a fixture). Alias `private` is accepted for the
subcommand.

Input formats supported:

- **Inventory**: real `cargo nextest list --message-format json` output:
  `rust-suites` keyed by binary id with `package-name`, `binary-id`,
  `binary-name` (optional fallback), and `testcases` map of test name to
  `{"ignored": ..., "filter-match": ...}`. `test-count`, when present, must
  equal the testcase count.
- **Results**: real nextest libtest JSON/JSONL output
  (`--message-format libtest-json` or `libtest-json-plus`): suite and test
  events with `type`, `event` (`started`, `ok`, `passed`, `failed`, `ignored`,
  `skipped`, `finished` + `status`), and names of the real form
  `crate::binary[@stress-N]$test[#attempt]`. Nextest-style per-test JSON lines
  with `binary_id` + `name` are also accepted. Malformed lines or events fail
  with exit 2.
- **Reference list**: the repository's `<binary id> <test name>` format with
  `#` comments; malformed or duplicate entries fail closed.

For the requested crates only, verification fails closed when:

- a requested crate has no suite in the inventory (`crate.missing`);
- a listed entry for a requested crate is not in the actual inventory
  (`list.stale`) or appears twice (`list.duplicate`);
- a required listed entry has no terminal passed result, failed, was
  ignored/skipped, or has a non-passed status (`required.missing_result`,
  `required.failed`, `required.not_run`, `required.not_passed`);
- a result test is absent from the inventory (`result.unknown`), a non-required
  result failed (`result.failed`), or a suite failed without a failed test event
  (`result.suite_failed`).

Unrequested crates are out of scope, except that any result event that does not
exist in the inventory still fails. `libtest-json-plus` names such as
`<package>::<binary-name>$test` (including hyphen/underscore crate naming,
unit-test lib targets and bin targets) are mapped to inventory binary ids.

`verify-private` never approves a diff; changes to the reference list still hit
the diff gate and require independent review.

## Merge checks

The merge script writes the exact binary diff, nextest inventory, JSON event stream
and private verification log under the Git directory in `osu-check-logs`.
If a review is required, give the reviewer `change.diff` and the check results.
Set `OSU_RS_AUTHOR` to the author identity and `OSU_RS_EVIDENCE_REVIEW` to the
independent review JSON path before rerunning. Keep the review outside the tree.
The JSON records the decision. Authenticate its origin independently.

The native inventory determines the platform. An explicit trailing
`# cfg(windows)` or `# cfg(not(windows))` on a reference-list entry accounts
for a test compiled out on the opposite platform. The report names it separately.
Any test present in the inventory must still pass if listed, including ignored
tests. A Linux run alone cannot certify the Windows database and pixel tests.
