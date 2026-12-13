---
name: helper-loop
description: Use when starting a helper agent on osu-rs work, or when a helper reports back. Covers the brief (build folder, job share, data linking, rules), the merge, the checks before committing, golden files the helper made, and the cleanup.
---

# Helper loop

The orchestrator hands port work to helpers in their own git worktrees and merges what they report. AGENTS.md holds the rules; this is the order of the work and what is easy to forget.

## Starting a helper

1. **Pick a build folder** no running helper uses: `V:/cargo-target/osu-rs-w1` to `w6` (`osu-rs-orch` is the orchestrator's). Build load, `CARGO_BUILD_JOBS` and nextest jobs follow AGENTS.md.
2. **Write the brief** with: the goal in the player's words; the files and `shortcut:` notes involved; "read AGENTS.md first"; the setup line `powershell -NoProfile -File C:/Users/nevi/Documents/osu-rs/tools/orch/link-data.ps1 <your worktree path>` (main's copy: the script finds main from its own location); `CARGO_TARGET_DIR` and `CARGO_BUILD_JOBS` for every cargo command; no git commits, no game windows, never touch `%APPDATA%\osu` or `%APPDATA%\osu-rs`; golden files only from two identical oracle runs; a checklist row moves to PROVEN only when the report names the test and the golden file it compares against, and says the compare is unmasked, has no widened tolerance and is not fed its own answers (otherwise the row is PORTED with a "To prove:" note); a time limit in wall-clock minutes (default 90) with "stop, report what is done and what is left" when it runs out; "never end your turn while a build, test or measurement is still running in the background: wait for it (`t3_background_wait` or the harness notice) or run it in the foreground in pieces under 3 minutes, because a helper that ends its turn stops for good"; the done line (clippy `-D warnings` and the `cargo test` command for its crates, real output, unfinished items, proposals for other folders).
3. **Start it** with the Agent tool, `isolation: "worktree"`, in the background, on the model and effort AGENTS.md gives that kind of helper. A helper on another machine (anzu, T14, T480s) gets the same time limit; check it at the limit and cancel it if it has not reported. Put each helper's start time and limit in the status note that starts it; at the top of every later turn, a helper past its limit is checked first (still building? then extend once by 30 min and say so; otherwise cancel and take its report). Two helpers that touch the same files are a merge clash later: give the second a note to share the first one's code, or run them one after the other.

## When a helper reports

1. **Check the copied golden files.** After the merge in step 2, `merge-helper.sh` prints the list it copied. Check that list, and check the report says two oracle runs agreed.
2. **Merge:** `bash tools/orch/merge-helper.sh <worktree>`. Exit 2 lists clashes to fix by hand.
3. **Check:** `bash tools/orch/check-merge.sh`. It writes paste-ready lines to `.git/osu-check-lines.txt`. Every failed check blocks the commit. A bloat FAIL from big-file growth is fixed by moving the new lines into another file before committing, not by explaining it in the message. A speed-budget FAIL taken while helpers build is rough: commit only if the change touches no drawing, audio or frame path, and add the measure to the re-measure list in the next summary under "Blocked on me" until a quiet-PC run clears it. Commits that reached `main` from another session or machine (the Mac mini, a Codex or Gemini thread) skip this step, so before the first merge of the day run `bash tools/check/bloat-budget.sh` on `main` and fix any OVER it shows first (2026-12-12: a 10-commit batch with no check lines left `renderer.rs` at 2514 lines and two own_lines budgets over). Read the report's "unfinished" list for a player-reachable `todo!`: fix it or turn it into an error before committing.
4. **Commit and push** one commit per helper. The message is in plain words, with the proof numbers, what is left, and the lines from `.git/osu-check-lines.txt`, ending `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. This holds for the orchestrator's own commits too. Then `powershell -NoProfile -File tools/orch/remove-helper.ps1 <worktree> <build folder>`; it must print unchanged map and golden counts.
5. **Update the desktop exe** when the game is closed: `bash tools/install-local.sh`.
6. **Tell the user** what changed for them, what is proven and how, and what is still open.
