# Profile and optimize map loading

In T3, "improve performance" starts the [performance workflow](../PERFORMANCE.md).
The commands here cover CPU map loading only. To identify a target run
`python -I tools/bench/slider_search/search.py --profile`. The temporary build measures
60 loads of long_hard after one warmup. profile.json lists median milliseconds for input
validation and raw reading, legacy decoding, building objects and storyboard scanning.
The largest stage suggests a starting point. Raw reading includes third-party parsing,
so inspect the local decoder callbacks before changing that stage. Timers and logging
are absent from candidate comparisons.

| --target | File in crates/osu-core/src | Work |
| --- | --- | --- |
| decode | legacy.rs | Parse lines and convert objects |
| build | beatmap.rs | Construct playable objects |
| storyboard | storyboard_start.rs | Scan for the earliest event |
| samples | samples.rs | Convert hit sounds |
| timing | timing.rs | Build and query control points |
| stacking | stacking.rs | Position overlapping objects |
| sliders | approx.rs | Construct slider curves |

For example, use `--target decode --agent round1.rs --train-only` for decoder feedback.
Each non-slider target requires a reviewed proposal. Without arguments the original
six-version slider experiment runs.

From the repository root run `python -I tools/bench/slider_search/search.py` (python3 on macOS).
Use a working native Rust toolchain with the osu-core dependencies already cached.
On the desktop the experiment used a temporary PowerShell session with
`$env:RUSTUP_TOOLCHAIN='1.99.0-x86_64-pc-windows-gnu'` and `$env:CARGO_BUILD_JOBS='2'`.
Allow a few hundred MB per run. Each run keeps its own .verify-state/slider-search-*
directory with build logs, binaries, results.json and a candidate.patch only if validation succeeds.

The runner copies osu-core into a temporary one-crate workspace and builds the real
load_playable function under fasttest. No game, audio, model service or network is involved.
It measures CPU work to decode already-loaded map bytes, construct playable objects and drop
the map. It excludes startup, file reads, audio, rendering and process launch.

The search varies which Bezier sizes get a specialized implementation. Two points can
be returned directly. Larger specializations store each subdivision in a fixed array
and reuse the original arithmetic. Lower-degree splines keep the original implementation.
First the runner tests sizes 2, 3 and 4 separately. It combines the fastest two,
then tries all three and an expansion to size 5. These are generated combinations
of a human-readable template. No model rewrites arbitrary code.

Before timing, a deliberately broken three-point curve (sliders) or changed map title
(other targets) must change the result. Each candidate must match the local fingerprint
of the playable map's Rust Debug output plus slider lengths and vertex bits on all 16
reference maps with no mods. Debug output can omit fields. This screen cannot prove
parity on other inputs or replace the golden tests. Compare within one toolchain and machine.

The runner ranks candidates by median paired time reduction on long_hard, with
six alternating pairs of 60 loads per version. It evaluates only the fastest positive
candidate on the other 15 maps, timing six passes over the set per sample. A patch
requires a positive median reduction and at least 9 wins in 12 alternating pairs.
These are screening criteria. Confirm on an idle target computer before drawing
conclusions about small changes. Keep the current code if the advantage disappears.

A patch is a proposal. Run the usual crate checks, lazer oracle comparisons, review
and merge checks before applying any change to the game. Never replace golden files
with results from this experiment.

## T3 proposals

The T3 workflow coordinates two agents, including
feedback from the first run. The Python command alone never launches an agent.
Only run trusted proposals after inspecting the full diff. A temporary Cargo workspace
isolates build files but provides no security sandbox.

    python -I tools/bench/slider_search/search.py --agent round1.rs --train-only
    python -I tools/bench/slider_search/search.py --agent round1.rs --agent round2.rs

Each valid input replaces the entire selected file in the disposable build. Each run archives valid
agent1.rs, agent2.rs etc. in argument order alongside results.json, including SHA-256
of UTF-8 source normalized to LF, errors and timing pairs. Training checks all geometry
but withholds the other 15 maps' timings and never emits a patch. The final run
remeasures all submitted candidates and applies the same selection criteria as above.

Use a host with a passing baseline for the separate lazer comparisons. On anzu the
original and second proposal passed all 163 tests with native Rust 1.100.1 using
`cargo test --profile fasttest -p osu-core --no-fail-fast`. The Windows GNU toolchain
above is for benchmarking only. Its Random mod comparisons need investigation.
