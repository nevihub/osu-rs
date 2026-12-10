# Bold goals: osu-rs notes

Read by the global `bold-goals` skill.

- **Loops:** `tools/bench/run_bench.py` (launch, pick to first frame, see `tools/bench/README.md`), `python tools/check/speed_budget.py --only <measures>`, `tools/bench/audio_loopback.py` (key to sound), oracle tests in `reference/golden`, offscreen pictures, `bash tools/check/real-setup.sh`.
- **Machines:** desktop for fast-PC latency, the T480s (hifumi) for low-spec and Intel graphics, anzu for Linux.
- **Briefs:** use `helper-loop` for the setup lines (build folder, jobs, data linking); add `--mute` and "keep working in one turn".
- **Fixed limits:** lazer's rules, judging and timing unchanged; pixels identical unless the user agreed.
- **Distilled merges:** CLAUDE.md's review, speed watch and bloat watch apply. Big files (over 2,500 lines) must not grow. A fixed slowdown adds a line to `tools/check/speed-budgets.json`.
