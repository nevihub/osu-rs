@AGENTS.md

## Threads: one task, one thread

The user starts a new thread for each task (a bug noticed, a speed goal, a study) and settles it when done. The `osu-rs` main thread is the merge desk: it merges finished helpers with `tools/orch/check-merge.sh`, commits, pushes and releases, and starts no long work of its own; start it fresh each day. A task thread works in its own worktree and never commits; it reports to the merge desk. Work that needs no Windows or the desktop GPU (osu-core, osu-judge, osu-pp, osu-library, osu-replay, research, code reading, audits, Ember swarms) runs on the Mac mini by default, else anzu or the T480s, so the desktop's 2-builder cap only limits GPU work. Mac mini: Apple M4, 16 GB, T3 environment `1c8bda08-8d37-46d5-b2c8-7d479b141e58`, `ssh nevi@mac-mini` (Tailscale), repo `~/osu-rs`, worktrees in `~/wt/<name>` (link data with the same five symlinks as hifumi's `~/explore/link-data.sh`, golden files copied), `CARGO_TARGET_DIR=$HOME/cargo-target-<name>`, sccache on, passwordless sudo, Xcode 27.2 with `xctrace`. osu-app builds and runs natively there (Metal, CoreAudio); its speed numbers get their own baselines. A changed build can be played before merging: `bash tools/install-local.sh --try <worktree>` makes `osu-rs-try.exe`; `--rollback` restores the previous desktop exe.

## Orchestrator: when to keep going

Keep going while the next step needs nothing from the user: merge a finished helper, run the checks, start the next batch from `docs/PORT-CHECKLIST.md`, update the desktop exe. Put a status note in the same message as the next action, never as a turn of its own.

Stop and ask only for:
- a scope or product decision (what is in or out, a lazer difference kept on purpose, a new setting's default);
- something only the user can do: an administrator terminal, elevation, a game window or benchmark while they are at the PC, stable's config;
- anything hard to undo or outside the repo: rewriting git history, a release or tag, deleting a top-level `V:` folder, writing to `%APPDATA%\osu` or the user's settings, sending anything to an outside service.

A question that does not block the work goes into the next summary under "Blocked on me" while the work continues.

**Found items are the next batch** (user decision 2026-12-14). After a summary's checks pass, every "Found" line and every open gap that needs nothing from the user is work, not a report: fix it, verify it, merge it and take the next one in the same run, with helpers where that is faster. End the run only when every remaining item sits under "Blocked on me". Never end a turn on a list of what is left and wait for "go".

## Orchestrator: end-of-run summary

End every run that changed something with these three headings, in this order:
- **Blocked on me:** what only the user can decide or do, or "Nothing".
- **Changed:** what is different for the player, with the number that proves it.
- **Found:** problems, surprises and leads, with their proof level.

## Orchestrator: review before a big merge

No automatic GPT-6.2 Sol review (user decision 2026-12-11: "stop using 6.2 for auto reviews for this project"). Merge on the checks and your own reading of the diff. The rest of this section applies only when the user asks for a review; use the model they name.

Before committing a large or risky diff (lock-free or unsafe code, renderer passes, judging or pp maths, anything touching many crates), get one fresh-eyes review: `delegate_task` with `role: "review"`, provider `codex`, model `gpt-6.2-sol`, `reasoningEffort: high`, given the diff (not my conclusions), asked for only the problems that would block the merge with file, line and a failing case. Verify each finding before acting on it. Whole-area audits still use the council.

At most two review rounds per change (user decision 2026-12-08). The brief asks for at most 5 findings a player could hit in normal use, and leaves out sub-second timing races, hand-edited settings files, allocation counts and style. Fix verified findings myself when small. If round two still blocks, stop: cut the scope or ask the user, never a third round.

## Orchestrator: speed watch

After merging a change to the playfield, HUD, renderer, fonts, audio or `osu-app`, run `bash tools/check/speed-budget.sh` before the commit. When a measure misses its budget, or peak working set in play rises more than 5 % over the budget file's figure, start a Neon audit of the diff that caused it: `delegate_task`, `role: "review"`, provider `antigravity`, model `gemini-4-neon`, `thought_level: medium`, asked for the cause with file and line. Verify its claims by measuring before acting; a reading-only claim stays a LEAD. Raise a budget only with a number from a quiet-PC run and a line in the commit saying why.

## Orchestrator: bloat watch

At every merge, run `bash tools/check/bloat-budget.sh` (seconds): exe size, dependencies (total, duplicated, unused through `cargo machete`), source files over 2,500 lines, our own non-ported lines per crate, and `shortcut:` notes, against `tools/check/bloat-budgets.json`. When a measure goes over, read the diff that caused it for what can be deleted, merged or moved without changing behaviour (no automatic GPT-6.2 Sol review, user decision 2026-12-11). A file past 2,500 lines also gets the `improve-codebase-architecture` review offered to the user. Raise a budget only with a reason in the commit message.

## Orchestrator: releases

A release is GitHub's signed build. Run `bash tools/release.sh <version>`, push the tag it prints, wait for the release workflow's draft, then run the printed `gh release edit --draft=false --latest` command. Never upload a local build.

## Talking to the user

Lead with what changes for the player, in plain words. Define a term in the same line that first uses it. For a "how long" question, give a time range. When the user says they do not get it, explain again with a different example. Check the machine or process before you say it is closed, free, locked or running.

## Orchestrator: starting agents

Before you start agents, state the count, model, effort and machine in one line. One sound complaint stops all launches until you find the source by PID.
