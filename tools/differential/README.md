# Differential checks

Use an eligible worker with the private reference data. Keep the capture directories outside the repository.
Only the lazer oracle produces expected results. A difference is a lead until reproduced and explained.

## Before merging

`bash tools/orch/check-merge.sh` verifies the fixture inventory, runs the Python runner tests, and follows
workspace dependencies from the changed crates to their consumers. Shared oracle inputs select the whole
workspace. Clippy and nextest run on the resulting selection. The merge run clears private corpus overrides.

The manifest covers top-level JSON and replay files in reference/golden, mods-proof and live-input, and the reference
.osu files. Nested UI captures retain their own per-test checks. To review a deliberate oracle refresh,
run `python3 tools/differential/fixtures.py --list > /tmp/candidate.sha256` and diff it against
`tools/differential/fixtures.sha256`. Check new and removed cases and their provenance before updating
the manifest. An incomplete local copy is never a reason to change expected hashes.

## Generate cases

Run from the repo root with .NET 10, Python 3.10+ and Rust. Use a fresh private output for every invocation.

```sh
dotnet build tools/lazer-oracle -c Release
python3 tools/differential/campaign.py /tmp/osu-cases-1
python3 tools/differential/campaign.py /tmp/osu-cases-2 --maps generated --profiles mixed timing --first 10 --count 20 --mods NM HD+HR DT
```

The runner builds the judge test once. For each combination it creates or copies a map, asks lazer for
autoplay, perturbs input and asks the headless player to judge it. Rust checks recorded passes and separately
generates the host schedule. Fresh macOS captures have a zero platform offset and the headless judge's initial
zero-time update. Canonical Windows captures keep the 15 ms clock. Specify compatible maps, profiles and plain
mod acronyms. An inapplicable profile or a refused oracle capture stops the run.

Each case has its own comparison.log. A mismatch stops the campaign and tries successively smaller chunks
of replay frames, retaining the endpoints and checking the failure category on each new oracle capture.
This can be slow. Check the reduced failure against the full case before promoting it. Reproduce confirmed
bugs with a permanent regression test and retain private oracle outputs with the other fixtures.
The reducer does not shrink map geometry or guarantee a globally minimal example.

### Trace an entire play

Use `--trace` to require a parallel input row for every pass. Each row contains raw replay x and y,
the effective action mask (left 1, right 2) and the sorted indices of tracked sliders. The original
judgment, offset, health, score and pass generation checks still run. The checked-in schedule uses
16 ms host steps. Private captures can use `ORACLE_STEP_MS`. A host update can contain several
frame-stability passes, especially under Double Time.

```sh
python3 -I tools/differential/campaign.py /tmp/traced --trace --collect --first 7 --count 1 --maps generated repeat_sliders --mods NM ST HD+HR DT HT CL AP RX
python3 -I tools/differential/campaign.py /tmp/traced --trace --compare-only --first 7 --count 1 --maps generated repeat_sliders --mods NM ST HD+HR DT HT CL AP RX
```

`--collect` finishes the requested comparisons and fails if any differ. Invalid or missing evidence
still stops the run. `--compare-only` reuses the selected inputs and writes `recheck.log` in each
case. It requires the same seeds, maps, profiles and mods. Capture directories must stay private.

### Exercise live input without a desktop

```sh
python3 -I tools/differential/live_input.py /tmp/live-input
python3 -I tools/differential/live_input.py /tmp/live-input --compare-only
```

The headless player receives virtual keyboard and pointer reports from `live-reports.json` on
`live.osu`. Both clients process the same batches and actual gameplay clock values at 240, 576
and 1,000 updates/s with No Mod and Strict Tracking. The real player has no replay handler.
The comparison allows 0.001 gamefield units for the inverse screen transform and 1e-8 ms for
judgment clock and offset at each recorded update. It also tests a delayed drain on Rust's own
clock. A separate capture can have slightly different fractional clock values during interpolation.
At 240 Hz the update around 4,100 ms can fall just before or after the slider ends. This moves
the parent judgment and the release of tracking by one update. Compare at each recorded clock
value without rounding. The slider hold regression in `osu-judge/tests/it/rules.rs` covers both.

The same module runs the event-time control and feeds the script in one batch and one
report at a time. It checks the aim and grade differences in the [worked example](../../docs/GAMEPLAY-FIDELITY.md#one-script-three-circles).

Each capture checks the oracle's silent-device guard. Keep the six verified
`<hz>-<mods>.json` files under `reference/golden/live-input` for the regular local test.
Review map identity, version and the exact six additions to the fixture manifest on refresh.
The shared chart is LF-only so its map identifier is stable across worktrees.

### Inspect a private play

Set `OSU_RS_INPUT_TRACE=1` for one process and optionally `OSU_RS_TRACE_FROM_MS` to a map time.
Use a disposable profile, `OSU_RS_DIAG_DIR` and `--mute`. Play manually and exit normally.
The client writes a timestamped `run-*.json` on exit. Pass that file to
`python3 -I tools/differential/input_trace.py` for a local summary. Only an explicit
export makes a `latest.json` copy.
Keep the raw file private. It contains player settings, paths, actions, cursor positions and map data.

Each play keeps at most 4,096 button edges, 4,096 positions and 4,096 dispatch results. The
audio log holds 8,192 sample starts. Check omitted, unavailable, pending and dropped counts.
The summary separates window events from raw presses. With high precision disabled, Windows
can combine several mouse moves. Pure uses a matching raw timestamp when available and
accepts only the window's delivered position. A timestamp cannot recover a skipped position.
`assignment_minus_report` is signed map
time. Other durations start at the operating-system report, except the device's delay estimate.
Mix timing counts layers, so one press can contribute multiple starts. A press may have no
immediate result or sound. Missing samples stay null. A present return measures the CPU call.
Scan-out, physical input-to-photon latency and acoustic delay require other evidence.

## Motion and audio

Use the executable paths and capture prerequisites documented in tools/video-compare and tools/audio-compare.
Set DOTNET_ROOT to the SDK installation on Unix. Motion needs NumPy and Pillow, audio capture analysis needs
NumPy and SciPy. Use at least 640 by 480 pixels. Motion-only runs need no video encoder.

```sh
python3 tools/video-compare/video_compare.py --motion-only --clips main-menu,player --out /tmp/osu-motion
python3 tools/audio-compare/audio_compare.py --clips hitsounds --out /tmp/osu-audio
python3 tools/differential/media.py /tmp/osu-audio/hitsounds
```

motion.json records the mean absolute RGB error, change on each side and the error between signed frame
changes at each aligned timestamp. windows.json adds 10 ms RMS levels and dominant spectral bins to the
existing onset, pan and spectrum report. These are diagnostics. A spectral peak alone cannot identify
pitch or a specific overlapping sample. Keep pixel oracles and device timing checks separate.

## Linux screenshots

On a Linux worker with a Vulkan display, build the pinned oracle with .NET 10.
Use a Python environment with Pillow and NumPy on PATH, plus vulkaninfo, Cargo
and the usual private test inputs. Pin a single Vulkan driver for both programs.
This example uses Hifumi's Intel graphics. The oracle runs hidden with sound off.

```sh
export DISPLAY=:0 VK_DRIVER_FILES=/usr/share/vulkan/icd.d/intel_icd.json
export CARGO_BUILD_JOBS=2
dotnet build tools/lazer-oracle -c Release -o "$HOME/linux-oracle"
oracle="$HOME/linux-oracle/lazer-oracle"
python3 tools/differential/linux_pixels.py "$oracle" "$HOME/linux-ui" --group ui
python3 tools/differential/linux_pixels.py "$oracle" "$HOME/linux-game" --group gameplay
python3 tools/differential/linux_pixels.py "$oracle" "$HOME/linux-blur" --group background
```

Each command needs a new output folder. It captures lazer frames there, checks
the renderer and dimensions, then runs the existing Rust comparisons with their
usual limits. The groups cover 19 interface checks, 9 gameplay checks and one
background check. The two Stable checks still use the original Windows captures.
The gameplay group can take considerably longer because it plays through breaks.

Add `--compare-only` to repeat a group after a Rust change on the same machine.
Keep the original checkout and its linked inputs in place. The runner checks
the driver, device, pinned version and file hashes before reuse. Capture again
in a new folder after a driver or oracle change. Keep Windows checks separate.

## Other opt-in Linux checks

With the same oracle and a populated Linux lazer library, run

```sh
python3 tools/differential/linux_extras.py "$oracle" "$HOME/.local/share/osu"
```

The runner uses cargo-nextest and the NuGet packages restored by the oracle
build. Pass `--packages DIR` for a nondefault NuGet cache. It copies the database
and configuration to a private temporary folder, links the read-only song files,
and generates new library, skin and offset answers for that copy. It also runs
the sample audio, skin, import and replay checks. The audio checks decode files
without opening a sound device. Measurements here have no performance limits.
Run the three speed checks separately on a quiet machine with the speed budget
script. The Windows-specific offset values and the check requiring over 100
difficulties stay in the Windows run.
