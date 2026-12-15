# osu-rs

A lightweight osu!standard practice client in Rust, for one person's own use. osu!lazer is the truth for every game rule.

Goal: a one-to-one port of lazer for osu!standard (gameplay visuals, behaviour and the offline UI: main menu, song select, mod select, player loader, player, results, settings), plus practice tools (speed, difficulty overrides, seek, section loop, instant restart, offsets), and much faster than lazer. Scope, checks and speed limits: `docs/LAZER-PORT.md`. Progress: `docs/PORT-CHECKLIST.md`, one row per thing a player sees; a worker whose oracle test lands moves that row to PROVEN (`python -I tools/checklist_count.py` prints the share).
Out of scope: anything online or multiplayer (except the beatmap listing's map downloads from a mirror, kept on purpose), Fun mods (a practice client, not a fun client), editor, skin editor, storyboards, video, other game modes.

## Layout and owners

Each worker owns one folder and edits only that folder. A change you need in another folder goes in your report as a proposal.

| Folder | Job | May depend on |
|---|---|---|
| `crates/osu-core` | Game rules. Headless: runs with no window, sound or GPU. | `rosu-map`, `md5`, `serde_json` |
| `crates/osu-audio` | Sound output and the game clock. | `osu-stretch`, `cpal`, `symphonia`, `windows` (Windows) |
| `crates/osu-render` | Draws a `Scene` (a list of shapes). Knows no game rules. | `wgpu`, `winit`, `bytemuck`, `fontdue`, `image`, `pollster` |
| `crates/osu-judge` | Hit judging, combo, accuracy. Headless. Matches lazer's judge files. | `osu-core`, `serde_json` |
| `crates/osu-stretch` | Speed change that keeps pitch. Pure maths, no sound device. | nothing |
| `crates/osu-library` | Finds maps in the user's lazer library (read-only) and in `.osz` files. | `osu-pp`, `zip`, `serde_json`, `md5`, `windows-sys` (Windows) |
| `crates/osu-skin` | Reads a lazer skin: files, `skin.ini`, images, sounds. No drawing. | `image`, `zip`, `serde_json`, `sha2` |
| `crates/osu-ui` | A small retained layer copied from osu-framework (drawables, layout, transforms, easing, hit-testing) that writes a `Scene`; lazer screens are ported onto it. Checked against `framework-fixtures` oracle output. | `osu-render`, `image` |
| `crates/osu-lazer` | Lazer's game-side UI and gameplay drawables ported onto `osu-ui` (pause overlay, dialog buttons, Argon pieces, ...). Headless; checked with tree, event and pixel compares against the oracle. | `osu-ui`, `osu-render`, `osu-core`, `osu-judge`, `image`, `memchr`, `icu_collator` |
| `crates/osu-menu` | The song menu: search, list, pick. Builds a `Scene`; no window, no sound. | `osu-render`, `osu-library`, `fontdue`, `memchr`, `image` |
| `crates/osu-pp` | Star rating and performance points (pp) for osu!standard. Headless: reads `.osu` bytes, no window, no sound, no files. | `osu-core` |
| `crates/osu-replay` | Reads and writes lazer `.osr` replay files. Headless. | `osu-judge`, `lzma-rust2`, `serde_json` |
| `crates/osu-update` | Update checks against GitHub releases, download with SHA-256 check, install or portable swap. Also owns the program's one TLS setup (`ring_tls`). Headless. | `ureq`, `rustls`, `zip`, `sha2`, `serde_json` |
| `crates/osu-mirror` | The beatmap mirror client behind the beatmap listing: search and direct `.osz` download, no osu! login. Headless. | `osu-update`, `ureq`, `serde_json` |
| `crates/osu-practice` | Practice tools' headless data: replay analysis, replay folder watcher, replay report. Headless. | `osu-core`, `osu-judge`, `osu-replay`, `osu-pp`, `osu-library`, `serde_json` |
| `crates/osu-app` | The window. Joins rules, sound and drawing. | every crate above |
| `tools/lazer-oracle` | C# program that runs lazer's own code and prints its answers as JSON. | lazer NuGet packages |
| `reference/golden` | Oracle answers. Format: `reference/golden/SCHEMA.md`. | |
| `reference/maps` | Test maps copied from the user's library. | |
| `reference/upstream` | Read-only source of lazer, osu-framework, taiko-rs, rosu-map. Versions: `reference/upstream.lock`. | |

## Rules

- **Oracle is the truth.** A rule matches lazer once a test compares it to an oracle file in `reference/golden`. Golden files change only by re-running the oracle. When a test disagrees with a golden file, the Rust code is what changes.
- **Port from source.** Read the lazer code in `reference/upstream/osu` and mark ported logic with `// lazer: <file> <Class.Method>`. Use `f32` where lazer uses `float` and `f64` where it uses `double`, so results match to the last digits.
- **Stable look.** A file that only draws the stable look (Presentation=Stable) carries one `// stable: <captures it matches>` line under its module doc; the bloat check counts it in `stable_lines.<crate>`, not `own_lines`.
- **Unfinished work fails loudly.** Use `todo!("what is missing")` or return an error, and list it in your report. Every function either does the real thing or stops the program.
- **Time is audio time.** Rules take times as `f64` milliseconds. Results are the same at any frame rate.
- **Measure, then optimize.** A speed claim comes with the number and the command that produced it.
- **Read crate APIs from source.** Versions here are newer than your memory: `wgpu` 30, `winit` 0.30, `cpal` 0.18, `symphonia` 0.6. Check `~/.cargo/registry/src` or `cargo doc` before using an API.
- **The user's lazer data is read-only.** `%APPDATA%\osu` is opened only for reading; a tool that needs to open the database works on a copy in a temp folder.
- **Licences.** MIT code (lazer, taiko-rs, rosu-map, rosu-pp) may be ported with a credit comment. BSD-3-Clause code may be ported in its own file with its full notice kept at the top (`crates/osu-core/src/ucrt_trig.rs`, from AMD AOCL-LibM). GPL projects (McOsu, danser) are for ideas only.
- **One main conversation.** Keep status, decisions and follow-ups together in the user's chosen thread. Summarise helper results there.
- **Disk space.** Check free space before large builds and during long runs. When space runs low, clear stale osu-rs build artifacts and disposable test output without waiting for another request. Verify the paths and that no active build or worktree uses them. Preserve source, patches, private test inputs, settings, game data and rollback copies. Never follow links or junctions when cleaning. Report the space reclaimed.
- **Git belongs to the orchestrator.** Workers never commit, branch, stash or push. The orchestrator commits each checked merge, then pushes `main` to origin.
- **Settled decisions.** Settled user decisions live in `docs/DECISIONS.md`. Do not ask for them again.
- **Label what you know.** A claim about lazer's behaviour is PROVEN (oracle output or a test), STRONG (read in the source) or LEAD (a guess). A guess in code is `// shortcut: <limit>, <when to upgrade>`. A lazer question that takes over an hour becomes a `shortcut:` plus a line in your report.
- **Timed checks go last.** Workers prove with tests and quick runs. Speed numbers taken while other workers are building are rough; the orchestrator re-measures once on a quiet PC.
- **Silent runs.** Every agent run of the real game (`osu-app.exe`, `osu-rs.exe`, `cargo run -p osu-app`) passes `--mute`; the user is at this PC. Tests use the fake audio device and the oracle's "No sound" device, so they make no sound.
- **Stop only what you started.** End a process by the PID your own command created, never by name.
- **Spend few tokens.** Grep before reading; read ranges of large files; let a script do heavy reading and print one summary line.

## Models

The orchestrator is the only session on a top model. Code-writing helpers run on Sonnet 5.5 at medium effort at most, or until 2026-12-15 on `opencode/muse-ember-1.1-free` at variant `max` (delete this clause on 2026-12-16). Read-only helpers run on Haiku 5.5: finding code, summarising lazer source before a port, reading logs and long outputs, writing docs. Reviews and audits keep the models CLAUDE.md names. The `.claude/settings.json` hook covers only the Agent tool, so a `delegate_task` brief states its effort itself. "Audit with <model>" means one agent on that model, unless the user says swarm.

## Commands

Windows. .NET 10 lives in the project: `.tools/dotnet/dotnet.exe`.

```sh
cargo clippy -p <crate> --all-targets -- -D warnings   # while working, and once at the end
cargo nextest run --cargo-profile fasttest -p <crate>  # once at the end (about half the wall time of cargo test; config in .config/nextest.toml)
cargo test --doc -p <crate>                            # doc tests (nextest does not run them), when the crate has any
cargo nextest run --cargo-profile fasttest -p osu-lazer argon_playfield   # pixel and timing tests while iterating (filter = old file name)
```

nextest (`~/.cargo/bin/cargo-nextest.exe`, the prebuilt from get.nexte.st) runs each test in its own process and all binaries at once; `pixel_lock()` stays in the code for plain `cargo test`, which still works. Integration tests: one binary per crate, `tests/it/main.rs` with one `mod <old file name>;` per file (osu-app, osu-core, osu-judge, osu-lazer, osu-render, osu-ui), so a run links once. Select tests with `--test it <module or test name>`. Tests that count allocations need a `#[global_allocator]`, and a binary allows one, so each crate has at most one such binary: `tests/no_alloc` (osu-lazer's is a folder with one shared allocator in `counting.rs`, run with `--test no_alloc`) or `robustness`. Shared test helpers live in `tests/common/mod.rs` (osu-app, osu-lazer). A new test file in those crates goes in `tests/it/` plus its `mod` line. Tests share one process: use unique temp names, never `set_var`, and take `pixel_lock()` (osu-lazer) around anything that renders offscreen, because osu-render's atlas order is process-wide. A new wall-clock test adds its `threads-required = "num-cpus"` override in `.config/nextest.toml` in the same commit.

Run `powershell -NoProfile -File tools/orch/link-data.ps1 <worktree>` from main to share large read-only inputs and copy private oracle files into a new worktree. Re-run it on older worktrees before recapturing goldens. The orchestrator merges with `bash tools/orch/merge-helper.sh <worktree>`. Append the new or recaptured golden paths relative to `reference/golden` and regenerate `Cargo.lock` if it conflicts. Use `tools/orch/remove-helper.ps1 <worktree> [<build folder>]` to unlink the junctions and remove the worktree.

While several workers build at once, each gets its own build folder so builds do not wait on each other: `CARGO_TARGET_DIR=V:/cargo-target/osu-rs-w1` to `osu-rs-w6`, a free one picked by the orchestrator. Use only these names (plus `osu-rs`, `osu-rs-orch`, `osu-rs-diag`): they are listed in sccache's `basedirs` (`%APPDATA%\Mozilla\sccache\config\config`, not in git), which lets a fresh folder take ~140 compiled dependencies from cache. Any other folder name rebuilds them all. The orchestrator deletes a worker's build folder and its worktree (`git worktree remove`) once its work is merged; V: is 128 GB and fills up.

The PC has 12 threads. While the user is at the PC, run at most 2 builders, each with `CARGO_BUILD_JOBS=2` and nextest `-j 2`. When the user says they are away, give each builder `CARGO_BUILD_JOBS=<12 / number of builders>` (at least 3) in its brief.

The desktop shortcut runs a copy of the game, `osu-rs.exe` in the repo root: `bash tools/install-local.sh` builds the release and copies it there (close the game first). `python tools/shortcuts.py [<crate>]` counts or lists the `shortcut:` notes. An offscreen picture with `OSU_RS_STATS=1` (or `hover`) shows the stats overlay; it runs on real time, so add `--settle 800` for its fade-in.

Pixel and timing tests need optimized code: run them with `--profile fasttest` (release without LTO, incremental), which rebuilds after an edit in seconds where `--release` takes over a minute. Use `--release` only for a final speed number.

Iterate with clippy, not `cargo check` or `cargo build`: clippy and check share one build of the dependencies, and test and build share the other, so mixing more than these two commands compiles everything twice. `cargo test` proves the build, so no separate `cargo build`. `--lib --bins --tests` skips linking the examples; clippy `--all-targets` still type-checks them.

## Done

Clippy and tests pass for your crate, and your report shows the real output of each, what is unfinished, and any proposal for another folder.
