# osu-rs

Build a lightweight Rust practice client for personal use. Match osu!lazer one-to-one for osu!standard gameplay, visuals and offline UI while running much faster. Keep speed and difficulty overrides, seek, section loops, instant restart and offsets. Offline osu!standard only, plus the map and skin download listings.

Read [scope and budgets](docs/LAZER-PORT.md) and respect [settled decisions](docs/DECISIONS.md). Track player-visible gaps in the [checklist](docs/PORT-CHECKLIST.md). When an oracle test lands, its worker marks the row PROVEN. Count progress with `python -I tools/checklist_count.py`.

## Fidelity and safety

- Port from `reference/upstream/osu`. Mark logic with `// lazer: <file> <Class.Method>`. Match float precision exactly. Use audio time in f64 milliseconds and keep results frame-rate independent.
- Prove parity with tests against `reference/golden`. Fix Rust on mismatches. Only regenerate golden files with the oracle. Never skip oracle checks.
- Label claims PROVEN (oracle or test), STRONG (source) or LEAD (guess). Mark guesses `// shortcut: <limit>, <when to upgrade>`. After an hour on an unresolved lazer question, mark and report it. Missing functionality must return an error or stop with a descriptive `todo!`.
- Keep `%APPDATA%\osu` read-only. Open databases only on temporary copies. Never modify upstream source.
- Credit MIT ports. Keep BSD-3-Clause ports in separate files with full notices. Use GPL projects for ideas only.
- Run the game with `--mute`. Use fake test audio and the oracle's "No sound" device. On a sound complaint, halt launches until the source PID is identified. Stop only PIDs you started.

## Work and ownership

Keep status, decisions, helper results and follow-ups in the thread the user chose. Only the main orchestrator uses Git: it commits checked work and pushes main to origin. Task threads and helpers report back instead. Use separate worktrees for long tasks.

Before changing crates, check [ownership and allowed dependencies](docs/ARCHITECTURE.md#layout-and-owners). Check installed crate source or cargo docs for APIs.

Before helpers or long jobs, follow [machine selection and load limits](docs/MACHINES.md).

For requests like "improve performance", "make it faster" or "reduce stutter", follow the [performance workflow](tools/bench/PERFORMANCE.md) automatically. Choose the bottleneck from measurements. The user need not name a skill, metric or file.

Within scope and permissions, continue through checks, merges, local installs and the next ready checklist items. Fix and verify discovered issues in the same run until only user blockers remain. Continue independent work while questions are open. Ask for product decisions, elevation, user-only inputs, history rewrites, tags or releases, top-level V: deletions, user data or settings changes and external submissions beyond authorized pushes.

## Verification and delivery

Read [development procedures](docs/DEVELOPMENT.md) before worktree setup, builds, tests or installation. On an eligible worker run:

```sh
cargo clippy -p <crate> --all-targets -- -D warnings
cargo nextest run --cargo-profile fasttest -p <crate>
cargo test --doc -p <crate>  # when the crate has doc tests
```

Report actual results and unfinished work. Give the command and measured number for speed claims.

Before merging, reviewing or releasing, follow [quality checks](docs/QUALITY.md). They cover the merge script, speed and bloat budgets, the real-skin check and review limits. A missing or failed required check blocks merging.

Before you merge work or report it done, have Astra 6.3 verify it automatically, without asking: one read-only `delegate_task` with `providerInstanceId: codex`, `model: gpt-6.3-astra`, `reasoningEffort: medium`. Send the request, diff, check results and absolute paths to affected captures, recordings and lazer references. Ask it to look and listen for mismatches, since Claude cannot hear audio. Fix confirmed findings, then recheck. If Astra is unavailable, say the work is unverified by Astra.

Release only with user approval, using the [signed GitHub workflow](docs/RELEASING.md).
