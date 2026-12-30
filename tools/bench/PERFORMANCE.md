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
3. For loading, or a broad request without usable evidence, run
   `python -I tools/bench/slider_search/search.py --profile` on a quiet eligible host.
   Read profile.json and start with its suggested target. Inspect the code inside that stage
   before assigning work. Stage times include callees and do not identify the hottest function.
   Record the scope of the measurement. Use python3 on Unix.

## Try two ideas through T3

Use the active T3 thread and its subscriptions. Check orchestrator_capabilities before the
first delegate_task in this thread. If unavailable, report that and run a local comparison
when possible. Keep one fixed baseline and a unique directory under .verify-state.

For map loading use [the map runner](slider_search/README.md). Set TARGET to the chosen
target and give the agent the corresponding file. For other metrics use the existing
benchmark directly in isolated builds. Reserve a different representative scene or workload
for final confirmation before starting. Keep the same checks in both builds.

1. Ask an implementation agent for one focused change with a hypothesis. For the map runner,
   request the entire replacement source in round1.rs in the scratch directory. For other
   benchmarks request a proposal in scratch and apply only the inspected change to an isolated
   copy. No Git, builds, extra helpers, game launches or other edits by proposers.
2. Read the complete diff before compiling. Preserve tests, arithmetic order and lazer parity.
   Reject unsafe code, unrelated changes, new dependencies, I/O or benchmark detection.
   Native builds run with your permissions. Copy exact sources, fixtures, runner and inspected
   proposals to a private directory when using a remote host.
3. Measure against the original. For maps run
   `python -I tools/bench/slider_search/search.py --target TARGET --agent round1.rs --train-only`.
   Read results.json in the printed directory. Give the next T3 agent the original, the first
   proposal, hypothesis, training measurements or rejection and relevant errors. Request
   round2.rs under the same constraints. Inspect again. Stop after two proposals by default.
4. Remeasure both against the original. For maps use
   `python -I tools/bench/slider_search/search.py --target TARGET --agent round1.rs --agent round2.rs`.
   Omit rejected changes. For other workloads alternate original and candidate order, compare
   paired samples, then confirm the best improvement on the reserved workload. Never feed
   those confirmation timings back to the agents. Keep the original if results are noisy,
   correctness changes, checks fail or the gain comes at a player-visible cost.
5. Check any resulting patch against the original. Run applicable crate, oracle and quality
   checks on an isolated candidate. Request independent read-only Opus Low review through
   T3 with the exact diff, references, baseline, results and logs. Report machine, command,
   absolute and relative change, checks and limits. A search alone ends with a proposal.
   When implementation is requested, follow normal repository merge rules before adoption.
