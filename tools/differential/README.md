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
