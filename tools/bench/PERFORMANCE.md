# Improve performance

Use this workflow when asked to improve osu-rs speed. Respect a specific symptom, platform,
budget or no-delegation request. For a question about speed, answer the question first.

## Choose what to measure

1. Check AGENTS.md, docs/MACHINES.md and the relevant parts of the [benchmark guide](README.md).
   Start with the user's symptom or the most recent comparable measurements for the current build.
   For a broad request, prioritize a reproduced player-visible regression or a failing speed budget.
   Read saved runs with `python -BI tools/bench/diag_summary.py --json <run-directory>`.
2. For stutter or FPS, examine the slow frames and their components together. For launch time,
   memory, cursor latency or retries, use the matching existing benchmark and its units. Keep
   the map, settings, hardware and toolchain fixed. Follow mute and desktop permissions.
   If a requested metric is unavailable, say what is missing. Never substitute map loading for FPS.
3. For a broad request without recent evidence, start with the [game runner](game_search/README.md).
   Use `python -I tools/bench/game_search/search.py --target field` for headless playfield work.
   Use judge for replay scoring, pp for live PP or stretch for audio processing. Inspect
   the relevant hot path before selecting source files. For full osu-app launch through
   muted frame export use offscreen. These workloads measure different
   amounts of work. Never rank them by comparing their raw elapsed times.
4. For map loading, run
   `python -I tools/bench/slider_search/search.py --profile` on a quiet eligible host.
   Read profile.json and start with its suggested target. Inspect the code inside that stage
   before assigning work. Stage times include callees and do not identify the hottest function.
   Record the scope of the measurement. Use python3 on Unix.

## Try two ideas through T3

Use the active T3 thread and its subscriptions. Check orchestrator_capabilities before the
first delegate_task in this thread. If unavailable, report that and run a local comparison
when possible. Keep one fixed baseline and a unique directory under .verify-state.

Choose the command prefix for the measured bottleneck. Supply actual paths and flags
yourself. The user need not name the benchmark.

* Game code uses `python -I tools/bench/game_search/search.py --target TARGET --source PATH`.
  Repeat --source for multi-file changes and request a mirrored directory per proposal.
* For other crates or full binaries, use the game runner's --probe or --driver interface.
  Adapt an existing benchmark where possible. Establish deterministic behavior checks,
  a training workload and a distinct confirmation workload before inviting proposals.
  Validate the baseline first. Respect launch, input, mute and display permissions.
* Map loading uses `python -I tools/bench/slider_search/search.py --target TARGET` from
  [the map runner](slider_search/README.md).

1. Ask an implementation agent for one focused change with a hypothesis. Request the
   entire replacement source in round1.rs in the scratch directory, or a directory
   for multiple sources. No Git, builds, extra helpers, game launches or other edits by proposers.
2. Read the complete diff before compiling. Preserve tests, arithmetic order and lazer parity.
   Reject unsafe code, unrelated changes, new dependencies, I/O or benchmark detection.
   Native builds run with your permissions. Copy exact sources, fixtures, runner and inspected
   proposals to a private directory when using a remote host.
3. Measure against the original by appending `--agent round1.rs --train-only` to the prefix.
   Read results.json in the printed directory. Give the next T3 agent the original, the first
   proposal, hypothesis, training measurements or rejection and relevant errors. Request
   round2.rs under the same constraints. Inspect again. Stop after two proposals by default.
4. Remeasure both by appending `--agent round1.rs --agent round2.rs` without --train-only.
   Omit rejected changes. Each runner alternates original and candidate order, compares
   paired samples, then confirms the best improvement on the reserved workload. Never feed
   those confirmation timings back to the agents. Keep the original if results are noisy,
   correctness changes, checks fail or the gain comes at a player-visible cost.
5. Check any resulting patch against the original. Run applicable crate, oracle and quality
   checks on an isolated candidate. Request independent read-only Opus Low review through
   T3 with the exact diff, references, baseline, results and logs. Report machine, command,
   absolute and relative change, checks and limits. A search alone ends with a proposal.
   When implementation is requested, follow normal repository merge rules before adoption.
