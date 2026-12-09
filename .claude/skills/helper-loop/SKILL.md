---
name: helper-loop
description: Use when starting a helper agent on osu-rs work, or when a helper reports back. Covers the brief (build folder, job share, data linking, rules), the merge, the checks before committing, golden files the helper made, and the cleanup.
---

# Helper loop

The orchestrator hands port work to helpers in their own git worktrees and merges what they report. AGENTS.md holds the rules; this is the order of the work and what is easy to forget.

## Starting a helper

1. **Pick a build folder** no running helper uses: `V:/cargo-target/osu-rs-w1` to `w5` (`w6` is packaging, `osu-rs-orch` is the orchestrator's). Give each running builder `CARGO_BUILD_JOBS = 12 / builders`, at least 3.
2. **Write the brief** with: the goal in the player's words; the files and `shortcut:` notes involved; "read AGENTS.md first"; the setup line `powershell -NoProfile -File C:/Users/nevi/Documents/osu-rs/tools/orch/link-data.ps1 <your worktree path>` (main's copy: the script finds main from its own location); `CARGO_TARGET_DIR` and `CARGO_BUILD_JOBS` for every cargo command; no git commits, no game windows, never touch `%APPDATA%\osu` or `%APPDATA%\osu-rs`; golden files only from two identical oracle runs; the done line (clippy `-D warnings` and the `cargo test` command for its crates, real output, unfinished items, proposals for other folders).
3. **Start it** with the Agent tool: Sonnet 5.5, medium effort, `isolation: "worktree"`, in the background. Two helpers that touch the same files (for example two dropdown ports) are a merge clash later: give the second a note to share the first one's code, or run them one after the other.

## When a helper reports

1. **Copy its new golden files first.** `reference/golden/*.json` and `reference/golden/ui*/` are gitignored: the merge does not bring them, and removing the worktree deletes them. Copy what the report names into main's `reference/golden/` with `cp -f` (main's golden files are read-only: link-data hard-links them into helpers) before step 4. Check the report says two oracle runs agreed.
2. **Merge:** `bash tools/orch/merge-helper.sh <worktree>`. Exit 2 lists clashes to fix by hand.
3. **Check:** clippy `-D warnings` and the tests of every crate the staged diff touches, in `V:/cargo-target/osu-rs-orch` with `OSU_RS_SETTINGS=$TEMP/orch-settings.json`. For playfield, HUD, skin or renderer changes also run the `real-setup-check` skill. For changes to the playfield, HUD, renderer, fonts, audio or `osu-app`, also run `bash tools/check/speed-budget.sh` (minimum of 3 runs against `tools/check/speed-budgets.json`); a miss blocks the commit until it is explained or fixed (CLAUDE.md, speed watch). Read the report's "unfinished" list for `todo!` paths the player can reach; a reachable one is fixed or turned into an error before the commit.
4. **Commit and push** one commit per helper, message in plain words with the proof numbers and what is left, ending with the Co-Authored-By line. The message quotes the summary line of every check step 3 required: real-setup (skin and `ok`/`PROBLEM` count), speed-budget verdict, and `bloat-budget.sh`'s last line. This holds for the orchestrator's own commits too, not only helper merges. A file already past 2,500 lines that the commit grows gets its before -> after line count in the message, because `big_files` counts files and stays `ok` while one grows. A required line missing means the check did not run: run it before committing (2026-12-07: d274ed9 drew stray dots with the player's skin and was reverted 11 minutes later; its message has no real-setup line, and 8791828 took `menu_screen.rs` to 2,527 lines with no bloat line; 2026-12-08: 36 of 66 code commits had no bloat line, and `menu_screen.rs` grew 2,465 -> 2,630 lines across them). Then `powershell -NoProfile -File tools/orch/remove-helper.ps1 <worktree> <build folder>`; it must print unchanged map and golden counts.
5. **Update the desktop exe** when the game is closed: `bash tools/install-local.sh`.
6. **Tell the user** what changed for them, what is proven and how, and what is still open.
