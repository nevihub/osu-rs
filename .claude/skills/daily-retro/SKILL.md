---
name: daily-retro
description: Use for the nightly retro of how the osu-rs work went (run by a scheduled task, or when the user says "retro"). Finds what slowed the work or annoyed the user, scores yesterday's process changes, and improves the process docs and this skill.
---

# Daily retro

A retro looks at the **process**, not the game: how the orchestrator and helpers worked, what the user had to correct, and which rules helped. It ends with one dated report and at most three small process changes, each with a way to tell tomorrow whether it helped.

You run alone, with nobody to ask. Read-only on code: no edits under `crates/`, `tools/` (except as listed below), `reference/`, no helpers, no game or benchmark runs, nothing sent outside the PC except the usual `git push`.

## Steps

1. **Gather the day.** Done when each line below has an answer or "none".
   - Commits since the last retro: `git log --since="<last retro date> 23:00" --format='%h %ad %s' --date=iso`. Count merges, fix-forward commits (a commit fixing one from the same day), reverts.
   - The user's own words: run `python -I .claude/skills/daily-retro/user_messages.py <since-date>`. It prints only the user's messages from the session logs. Corrections ("why", "no", "I thought", "dont", repeated requests) are the strongest signal. Also count nudges: messages that only ask "what's next", "so what now", "status" or say "go"/"yes do this" to a list the orchestrator could have acted on; each is a turn ended too early (2026-12-14: 5, which led to the keep-going rule in 42447d2f). Count "why is X running for N hours" as a helper overrun. The script reads every osu-rs session folder on the machine it runs on; most sessions run on the Mac, so also run it there: `scp .claude/skills/daily-retro/user_messages.py nevi@mac-mini:/tmp/um.py && ssh nevi@mac-mini 'python3 -I /tmp/um.py <since-date>; rm /tmp/um.py'` (2026-12-15: 1 message on the desktop, 23 on the Mac). Pass the since-time in UTC (local + 6 h).
   - Check lines in commits: of the commits touching `crates/`, how many quote a bloat line; of those touching `crates/osu-render crates/osu-skin crates/osu-lazer/src/argon crates/osu-app/src/play*` (use exactly these paths so days compare), how many quote a real-setup line. Loop over `git log --format=%h -- <paths>` and `grep -qi bloat` (or `real-setup`) on each body. For each file `bloat-budget.sh` lists as big, its line count at the last retro and now (`git show <hash>:<file> | wc -l`): `big_files` counts files, so a big file that keeps growing stays "ok".
   - Bare commits: commits since the last retro with a one-line message (`--format=%b` empty), or touching `crates/` with no `bloat` line in the body. They skipped `helper-loop` step 4; list them and what they touched. A missing `Co-Authored-By` trailer alone is not bare: Codex and Mac mini sessions commit without one (2026-12-13: 49 of 64 had no trailer, yet 47 of 54 crate commits quoted a bloat line). Count those separately as "non-Claude commits".
   - Watches: `bash tools/check/bloat-budget.sh` (seconds; in a T3 worktree `exe_mb` says "did not run" because there is no release exe, which is not an overrun); the last speed-budget verdicts quoted in commit messages, and how many say "memory unsupported" (a run on the Mac, where peak working set is not measured); `python -I tools/checklist_count.py`. When PROVEN rose since the last retro, open three rows that moved to PROVEN (`git log -p -- docs/PORT-CHECKLIST.md`) and check each names a test that compares with a golden file, unmasked, and that the golden is in the desktop main's `reference/golden` (a test whose golden is missing prints `skipped` and passes); quote the result (2026-12-11: 64 rows marked PROVEN on 2026-12-10 were demoted on re-reading).
   - Reviews and audits: commit messages and reports that cite Sol, Astra or Neon findings, and how many held up.
2. **Score yesterday's changes.** Open the latest `docs/retro/*.md`. For each change it made, write KEPT (evidence it helped), NO SIGNAL, or UNDO (it cost more than it gave), with the evidence. Undo an UNDO change now. Done when every change has a verdict.
3. **Find friction.** At most five items, worst first. Each names the cost (user corrections, a fix-forward, minutes or tokens lost, a check that missed a bug) and the evidence (commit hash or the user's words). Skip anything with no evidence.
4. **Change the process.** At most three changes, each a small edit to one of:
   - this skill (its steps, the script, the evidence list);
   - other skills in `.claude/skills/` the orchestrator uses (`helper-loop`, `real-setup-check`, `improve-codebase-architecture`);
   - the helper brief wording in `helper-loop`;
   - `tools/check/*-budgets.json` notes (never the numbers).

   Changes to `CLAUDE.md`, `AGENTS.md`, model choices, scope, safety rules or anything that costs more tokens go to the report under "Proposed for the user" instead. Each change states its check for tomorrow ("tomorrow: zero merges pushed before tests finish").
5. **Report.** Write `docs/retro/<yyyy-mm-dd>.md` (template below), commit it with the process edits in one commit ("Retro <date>: ..."), ending `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`, and `git push -q origin main`. Commit only the files you changed (`git commit -- <paths>`): the main checkout may hold someone else's staged work. If the checkout has a merge in progress or conflicts, write the report only and do not commit.

## Report template

```
# Retro <date>

## Yesterday's changes
- <change>: KEPT | NO SIGNAL | UNDO, because <evidence>

## Friction
1. <what went wrong>, cost <...>, evidence <hash or quote>

## Changes made
- <file>: <what changed>. Check tomorrow: <observable test>

## Proposed for the user
- <rule or scope change>, why, evidence

## Numbers
checklist <PROVEN %>, bloat <ok/over>, merges <n>, fix-forwards <n>, user corrections <n>
```

Write it through the `unslop` rules: plain words, numbers, no filler.
