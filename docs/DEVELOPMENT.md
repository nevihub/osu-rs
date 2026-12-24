# Development

Run commands from the repository root on an eligible [machine](MACHINES.md). See [AGENTS.md](../AGENTS.md) for required checks.

## Tests

On Windows, use the project .NET 10 executable at `.tools/dotnet/dotnet.exe`.

Integration tests: one binary per crate, `tests/it/main.rs` with one `mod <old file name>;` per file (osu-app, osu-core, osu-judge, osu-lazer, osu-render, osu-ui), so a run links once. Select tests with `--test it <module or test name>`.

Tests that count allocations need a `#[global_allocator]`, and a binary allows one, so each crate has at most one such binary: `tests/no_alloc` (osu-lazer's is a folder with one shared allocator in `counting.rs`, run with `--test no_alloc`) or `robustness`.

Shared test helpers live in `tests/common/mod.rs` (osu-app, osu-lazer). A new test file in those crates goes in `tests/it/` plus its `mod` line.

Plain `cargo test` shares a process within each binary. Use unique temp names, never `set_var`, and take `pixel_lock()` (osu-lazer) around anything that renders offscreen, because osu-render's atlas order is process-wide. A new wall-clock test adds its `threads-required = "num-cpus"` override in `.config/nextest.toml` in the same commit.

Pixel and timing tests need optimized code: run them with `--profile fasttest` (release without LTO, incremental), which rebuilds after an edit in seconds where `--release` takes over a minute. Use `--release` only for a final speed number.

For a focused pixel check, run `cargo nextest run --cargo-profile fasttest -p osu-lazer argon_playfield`. Use Clippy while iterating and skip redundant builds.

## Worktrees and build cache

Run `powershell -NoProfile -File tools/orch/link-data.ps1 <worktree>` from main to share large read-only inputs and copy private oracle files into a new worktree. Re-run it on older worktrees before recapturing goldens. The orchestrator merges with `bash tools/orch/merge-helper.sh <worktree>`. Append the new or recaptured golden paths relative to `reference/golden` and regenerate `Cargo.lock` if it conflicts. Use `tools/orch/remove-helper.ps1 <worktree> [<build folder>]` to unlink the junctions and remove the worktree.

On Windows with the V: build drive, while several workers build at once, each gets its own build folder so builds do not wait on each other: `CARGO_TARGET_DIR=V:/cargo-target/osu-rs-w1` to `osu-rs-w6`, a free one picked by the orchestrator. Use only these names (plus `osu-rs`, `osu-rs-orch`, `osu-rs-diag`): they are listed in sccache's `basedirs` (`%APPDATA%\Mozilla\sccache\config\config`, not in git), which lets a fresh folder take ~140 compiled dependencies from cache. Any other folder name rebuilds them all. The orchestrator deletes a worker's build folder and its worktree (`git worktree remove`) once its work is merged; V: is 128 GB and fills up.

Check free space before large builds and during long runs. When space runs low, clear stale osu-rs build artifacts and disposable test output without waiting for another request. Verify the paths and that no active build or worktree uses them. Preserve source, patches, private test inputs, settings, game data and rollback copies. Never follow links or junctions when cleaning. Report the space reclaimed.

## Local installation and diagnostics

A changed build can be played before merging: `bash tools/install-local.sh --try <worktree>` makes `osu-rs-try.exe`; `--rollback` restores the previous desktop exe.

The desktop shortcut runs a copy of the game, `osu-rs.exe` in the repo root: `bash tools/install-local.sh` builds the release and copies it there (close the game first). `python tools/shortcuts.py [<crate>]` counts or lists the `shortcut:` notes. An offscreen picture with `OSU_RS_STATS=1` (or `hover`) shows the stats overlay; it runs on real time, so add `--settle 800` for its fade-in.
