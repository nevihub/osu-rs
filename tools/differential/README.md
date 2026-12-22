# Differential checks

Use an eligible worker with the private reference data. Keep the capture directories outside the repository.
Only the lazer oracle produces expected results. A difference is a lead until reproduced and explained.

## Before merging

`bash tools/orch/check-merge.sh` verifies the fixture inventory, runs the Python runner tests, and follows
workspace dependencies from the changed crates to their consumers. Shared oracle inputs select the whole
workspace. Clippy and nextest run on the resulting selection. The merge run clears private corpus overrides.

The manifest covers top-level JSON and replay files in reference/golden and mods-proof, and the reference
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
