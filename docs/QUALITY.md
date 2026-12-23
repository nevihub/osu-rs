# Quality checks

Run commands from the repository root.

## Merge checks and requested reviews

After applying the worktree changes and before committing, the orchestrator reads the staged diff and runs `bash tools/orch/check-merge.sh` on an eligible machine with the required data. Record the summary lines in the commit. The script checks touched crates, always checks bloat and selects real-skin and speed checks by path. Run timed checks last on a quiet machine. A failed or unavailable required check blocks the merge. Never enable oracle skips.

For gameplay, HUD, skin, renderer or presentation changes, follow [real-setup-check](../.claude/skills/real-setup-check/SKILL.md) before merging or releasing. Reuse the merge run's output when it covers the change. Inspect the affected pictures, report fallbacks and distinguish still frames from motion.

For a user-requested review of a large or risky change (unsafe or lock-free code, renderer passes, judging, pp maths or many crates), give one fresh reviewer the diff without your conclusions. Use the model the user names and `delegate_task` with role `review` when applicable. Require a file, line and failing case for each blocker. Verify each finding before acting. Whole-area audits still use the council.

At most two review rounds per change. The brief asks for at most 5 findings a player could hit in normal use, and leaves out sub-second timing races, hand-edited settings files, allocation counts and style. Fix verified findings myself when small. If round two still blocks, stop: cut the scope or ask the user, never a third round.

## Orchestrator: speed watch

For playfield, HUD, renderer, fonts, audio or `osu-app` changes, use the merge check’s `bash tools/check/speed-budget.sh` result. When a measure misses its budget, or peak working set in play rises more than 5 % over the budget file's figure, start a Neon audit of the diff that caused it: `delegate_task`, `role: "review"`, provider `antigravity`, model `gemini-4-neon`, `thought_level: medium`, asked for the cause with file and line. Verify its claims by measuring before acting; a reading-only claim stays a LEAD. Raise a budget only with a number from a quiet-PC run and a line in the commit saying why.

## Orchestrator: bloat watch

At every merge, inspect the `bash tools/check/bloat-budget.sh` result for exe size, dependencies (total, duplicated, unused through `cargo machete`), source files over 2,500 lines, our own non-ported lines per crate, and `shortcut:` notes, against `tools/check/bloat-budgets.json`. When a measure goes over, read the diff that caused it for what can be deleted, merged or moved without changing behaviour. A file past 2,500 lines also gets the `improve-codebase-architecture` review offered to the user. Raise a budget only with a reason in the commit message.

For Stable-only drawing files, put `// stable: <captures it matches>` under the module doc. The bloat check then counts them in `stable_lines.<crate>`, not `own_lines`.
