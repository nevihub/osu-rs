# Game-wide performance search

Use the [performance workflow](../PERFORMANCE.md) from T3. This runner copies the workspace
crates, Cargo manifest, lockfile, build config and required app logo into a fresh .verify-state directory.
It can build any workspace package with a compatible probe, or an application binary with
a trusted driver. Only choose a workload that actually exercises the edited code.

## Ready-to-run workloads

Run from the checkout root on a quiet eligible host with cached Cargo dependencies.
Use python3 on Unix. With no proposals the runner checks repeatability of the original
output and measures three training samples. The default fasttest build is for screening.
Use --profile release for release comparisons.

    python -I tools/bench/game_search/search.py --target judge
    python -I tools/bench/game_search/search.py --target field
    python -I tools/bench/game_search/search.py --target pp
    python -I tools/bench/game_search/search.py --target stretch
    python -I tools/bench/game_search/search.py --target offscreen

| Target | Measures in milliseconds | Correctness screen |
| --- | --- | --- |
| judge | Full headless replay judging after loading, averaged over four passes | Replay outcome including judgements, score, health and pass times on five NM autoplay maps |
| field | Eight seconds of headless playfield updates including eight tree captures, after reaching the first object | Captured object lines and judgements on three maps with Argon assets |
| pp | Live PP updates for a simulated perfect play, excluding calculator setup | Every returned PP value by bits on five maps |
| stretch | Two seconds of synthetic noise and impulses through the time stretcher, no playback | Consumed frames and all output sample bits at three rate/channel settings |
| offscreen | Real osu-app process launch through single-frame PNG export and exit, muted without a window | Exact PNG bytes from three Argon gameplay scenes |

Judge, field and pp train on long_hard and confirm on the other maps. Stretch trains at 1.5x stereo
and confirms on 0.75x mono and 1.25x stereo. The field probe needs .assets/lazer and
reference data in the checkout. It samples the first host frame at or after each requested
time. It does not measure GPU presentation or FPS. For map loading use the separate
[map profiler](../slider_search/README.md). Offscreen needs the same assets and a working
graphics adapter. It trains on catmull and confirms on repeat_sliders and stacks. The cost
includes startup and PNG encoding, so use a separate presentation benchmark for FPS.

## Candidate search

    python -I tools/bench/game_search/search.py --target judge --source crates/osu-judge/src/judge.rs --agent round1.rs --train-only
    python -I tools/bench/game_search/search.py --target judge --source crates/osu-judge/src/judge.rs --agent round1.rs --agent round2.rs

Each --source names a production Rust file relative to the workspace root. Repeat it
for changes spanning modules or crates in the selected dependency tree. Each --agent
is a full replacement file for a single source, or a directory mirroring every selected
path. Review every changed line before execution, including any custom harness.
The directory isolates files, not permissions. Agent code and build scripts run natively.

The runner builds offline, checks the baseline output twice, and rejects build errors,
unchanged executables, changed output or invalid timings. Read the printed directory's
results.json, logs and individual diffs. Training uses six alternating pairs per proposal.
Only the best positive median reduction advances to twelve independent confirmation pairs.
A candidate.patch requires a positive median reduction and at least nine wins there.
The scratch sources are restored, so apply the patch to a separate clean copy for full
tests. The screen is limited to the checked outputs. Always run normal correctness,
oracle, review and quality checks before adoption.

## Other workloads and full application binaries

Have the coordinator prepare a fixed, reviewed harness before giving proposals to agents.
Keep it outside the files agents can change. The following are command templates.

    python -I tools/bench/game_search/search.py --package osu-menu --probe PATH_TO_RUST_EXAMPLE --source SOURCE --agent PROPOSAL
    python -I tools/bench/game_search/search.py --package osu-app --binary osu-app --driver PATH_TO_PYTHON_DRIVER --source SOURCE --agent PROPOSAL

A Rust probe is built as a Cargo example with the package's existing dependencies.
It receives PHASE and an absolute reference directory. A Python driver runs under
python -I and receives the absolute compiled executable path first, followed by those
same two arguments. It must use that binary, isolate user data, pass --mute on every
game launch, enforce display permissions and stop its own children even on failure.
Keep runs below the 300 second probe timeout. Never let proposals supply the driver.

* check prints deterministic nonempty evidence of the behavior on both workloads.
  Include useful output such as scored events or image fingerprints, excluding timings.
* train and holdout each print one finite positive cost, lower is better. Use distinct
  representative inputs. Specify --unit for custom metrics such as MiB or microseconds.
* Fail with a nonzero exit for missing data or incomplete runs. Send diagnostics to stderr.

Record the machine and exact command alongside results. Keep the same fixtures, compiler,
build profile and settings for the entire comparison. An app build needs a real display
benchmark for presentation claims. Only offscreen launches the game among built-in targets.
