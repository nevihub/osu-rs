# Search for faster slider construction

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

Before timing, a deliberately broken three-point curve must change the result.
Each candidate must match the original local fingerprint of slider path lengths and
vertex bits on all 16 reference maps with no mods. A matching fingerprint covers
only those fields and inputs. Compare within the same toolchain and machine.

The runner ranks candidates by median paired time reduction on long_hard, with
six alternating pairs of 60 loads per version. It evaluates only the fastest positive
candidate on the other 15 maps, timing six passes over the set per sample. A patch
requires a positive median reduction and at least 9 wins in 12 alternating pairs.
These are screening criteria. Confirm on an idle target computer before drawing
conclusions about small changes. Keep the current code if the advantage disappears.

A patch is a proposal. Run the usual crate checks, lazer oracle comparisons, review
and merge checks before applying any change to the game. Never replace golden files
with results from this experiment.
