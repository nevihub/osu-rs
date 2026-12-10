---
name: bold-goals
description: Use when the user asks to make osu-rs faster or lighter, fix bugs, find bugs, or playtest ("improve performance", "fix bugs", "playtest", "make it smoother", "cut memory"). Plans and briefs the work with a bold number, a test of what the player feels, wide exploration and small merges.
---

# Bold goals

From Theo's "Your prompts should feel delusional" (2026-12-10). An agent asked for 10% makes small tweaks. An agent asked for 5x questions the design. This skill turns a vague ask into agent briefs that get the second kind of work, and into merges that stay small.

## Steps

1. **Name the felt case.** Write one sentence for what the player waits for, sees or hits: "the menu takes a second to appear after a warm launch", "the first 5 s of a play stutter on the T480s", "results show the wrong accuracy after a seek". Check it against what the user said; a cold-launch number does not answer a warm-reopen complaint. Done when the sentence names a screen, an action and a PC.
2. **Find or build the loop.** Find the command that turns the felt case into a number or a red test: `tools/bench/run_bench.py`, `tools/check/speed_budget.py`, `tools/bench/audio_loopback.py`, an oracle test, an offscreen picture. If none exists, building it is the agent's first job, before any change. Done when the brief names the command and today's number (or "red" for a bug).
3. **Set the bold target.** Pick a goal that makes small tweaks useless:
   - speed: 3x to 5x faster, or under a fixed number of ms;
   - memory: half of today;
   - bugs: every bug of this kind in the area, plus a test for each;
   - playtest: play the real maps the player plays, on each PC that matters, until a new bug takes over 30 minutes to find.
   Write "do not be timid; big restructures are allowed in this exploration" into the brief. Done when the target is one number or one countable list.
4. **Brief the explorers.** Use `helper-loop` for the brief's setup lines, then add: the felt case, the loop command, the bold target, the fixed limits (lazer's rules, judging and timing unchanged, pixels identical unless the user agreed, `--mute`), a time limit, and "keep working in one turn". Ask for a report with the baseline breakdown, each change with before and after numbers, the full diff left in the worktree, and the wins ranked by gain per line of code. Pick the PC that shows the felt case: the T480s for low-spec, anzu for Linux. Done when each explorer has its own felt case and target.
5. **Distill.** An explorer's diff is never merged whole. Take its ranked wins from the top, port each into a small change on `main` with its own number, review it as CLAUDE.md says, and run the speed and bloat checks. Stop when the next win is under about 5% of the target, or costs more lines than it saves time. Done when each merged win has a commit with its number, and the rest are listed under Found.
6. **Keep the failures.** A bug found or a slowdown fixed becomes a test or a budget line (`tools/check/speed-budgets.json`) so it cannot come back. A target an explorer missed goes in the summary with how far it got and why.

## Notes

- Gemini 4 Neon is strong at performance work: CLAUDE.md's speed watch already uses it for audits.
- Big files (over 2,500 lines) must not grow in a distilled merge, whatever the explorer did.
- A changed thing the player sees, compared with lazer, still needs the user's yes.
