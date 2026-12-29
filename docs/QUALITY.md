# Quality checks

Run commands from the repository root.

## Merge checks and requested reviews

After applying the worktree changes and before committing, the orchestrator reads the staged diff and runs `bash tools/orch/check-merge.sh` on an eligible machine with the required data. Record the summary lines in the commit. The script checks touched crates, always checks bloat and selects real-skin and speed checks by path. Run timed checks last on a quiet machine. A failed or unavailable required check blocks the merge. Never enable oracle skips.

For gameplay, HUD, skin, renderer or presentation changes, follow [real-setup-check](../.claude/skills/real-setup-check/SKILL.md) before merging or releasing. Reuse the merge run's output when it covers the change. Inspect the affected pictures, report fallbacks and distinguish still frames from motion.

For a user-requested review of a large or risky change (unsafe or lock-free code, renderer passes, judging, pp maths or many crates), give one fresh reviewer the diff without your conclusions. Use the model the user names and `delegate_task` with role `review` when applicable. Require a file, line and failing case for each blocker. Verify each finding before acting. Whole-area audits still use the council.

At most two review rounds per change. The brief asks for at most 5 findings a player could hit in normal use, and leaves out sub-second timing races, hand-edited settings files, allocation counts and style. Fix verified findings myself when small. If round two still blocks, stop: cut the scope or ask the user, never a third round.

## GitHub checks

[checks.yml](../.github/workflows/checks.yml) runs Clippy, the tests and the doc tests on Windows, Linux and macOS for each push to main and each pull request. After pushing, look at the run and fix a red one in the same session.

GitHub downloads lazer's public resources ([get_lazer_resources.py](../tools/ci/get_lazer_resources.py)) and draws in software on Windows and Linux. It has no lazer reference data, so it leaves out the tests in [needs-reference-data.txt](../tools/ci/needs-reference-data.txt). A green run there never replaces `check-merge.sh`. When a new test reads `reference/` or a real lazer data folder, add its name to that list. Never add a test because it fails. In unit tests read such files with `reference_file`, not `include_bytes!`, or a clean checkout stops compiling.

## Orchestrator: speed watch

For playfield, HUD, renderer, fonts, audio or `osu-app` changes, use the merge check’s `bash tools/check/speed-budget.sh` result. When a measure misses its budget, or peak working set in play rises more than 5 % over the budget file's figure, start a Neon audit of the diff that caused it: `delegate_task`, `role: "review"`, provider `antigravity`, model `gemini-4-neon`, `thought_level: medium`, asked for the cause with file and line. Verify its claims by measuring before acting; a reading-only claim stays a LEAD. Raise a budget only with a number from a quiet-PC run and a line in the commit saying why.

## Orchestrator: bloat watch

At every merge, inspect the `bash tools/check/bloat-budget.sh` result for exe size, dependencies (total, duplicated, unused through `cargo machete`), source files over 2,500 lines, and `shortcut:` notes, against `tools/check/bloat-budgets.json`. Per-crate line counts (`own_lines.*`, `stable_lines.*`) are informational only (user decision 2026-12-25). A file past 2,500 lines also gets the `improve-codebase-architecture` review offered to the user. Raise a budget only with a reason in the commit message.

For Stable-only drawing files, put `// stable: <captures it matches>` under the module doc. The bloat check then counts them in `stable_lines.<crate>`, not `own_lines`.

## Evidence review

`check-merge.sh` checks the architecture, test map and verification tools and
reconciles private test results against the reference list. It keeps testing
when a diff needs review so the reviewer can inspect the results. See the
[evidence guard](../tools/check/evidence.md) for exact-diff approval and the
[distributed checks](../tools/verify/README.md) for matching worker reports.
