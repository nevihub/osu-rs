# Audio loopback rig (Tier 2): key press → hitsound leaving Windows

`audio_loopback.py` measures press-to-onset latency for osu-rs and portable lazer with one external rig:
WASAPI loopback capture of the default output device + synthetic `SendInput` presses at recorded QPC times.
Method and publishing contract: `C:\Users\nevi\AppData\Local\Temp\audio-study-b.md` sections 4 and 6.
This measures shared-mode audio only (loopback taps the shared engine mix; an exclusive-mode stream does not
appear). Sound plays during the run (no `--mute`): run it when the PC is unattended.

## Run it

```
python tools/bench/audio_loopback.py --rounds 3 --presses 100 --out D:/loopback-out
python tools/bench/audio_loopback.py --rig-check-only   # detector/direct-play self-checks, no game
python tools/bench/audio_loopback.py --clients osu-rs --rounds 1 --presses 12   # shake-down
```

Defaults: osu-rs exe `osu-rs.exe` in the repo root (pass `--osu-rs V:/cargo-target/osu-rs-w5/release/osu-app.exe`
for a worktree release build), lazer only from the portable copy `--lazer-dir V:/lazer-bench/pkg/lib/app`
(must contain `framework.ini`, which is what keeps its data there; the script refuses otherwise and refuses
while any `osu!.exe` is already running). Needs Python + numpy. One round ≈ 100 × 600 ms of presses plus
setup; the full session (3 rounds × 2 clients + rig check + lazer map import) is roughly 15 minutes.

Output folder: `audio-loopback-results.json` (environment, per-press samples, per-round and pooled
nearest-rank p50/p95/p99/max/mean, misses per round, Tier-1 residual for osu-rs, rig error estimate,
`external_audio_latency_ms` in the bench chart's shape), `captures/*.wav` (mono capture per round),
`testmap/loopback-tier2.osz`, per-round logs/settings/diag copies. Results are rewritten after every round,
so a stopped run still leaves a usable file (with the failure recorded).

## How a round works

1. Loopback capture starts on the default render endpoint (shared, `AUDCLNT_STREAMFLAGS_LOOPBACK`).
   Every packet's device position + QPC timestamp is kept; frame times are interpolated between packets,
   so observer polling jitter never enters the numbers.
2. The client starts (job object; stopped by that job only). osu-rs: temp settings/diag/songs under a temp
   root, `OSU_RS_NO_LAZER=1`, temp `APPDATA`/`LOCALAPPDATA`, `OSU_RS_ASSETS=<repo>/.assets/lazer`, shared
   audio, borderless, unlimited frame limit, `--music-volume 0.28 --effects-volume 1.0 --volume 1.0`,
   `--no-fail-practice`, `--skin argon`, `--osz <testmap>`. Lazer: `WindowMode=Borderless`,
   `FrameSync=Unlimited` in `framework.ini` and the Argon skin GUID in `game.ini` (both backed up and
   restored after the round), driven P/P/P → search "loopback" → plain Enter (no autoplay).
3. The test map's audio is silence with one click at 500 ms (the anchor). The harness waits for that click
   in the live capture, then sends one Z press per circle at anchor + (circle time − 500 ms) + jitter
   (uniform ±30 ms, seeded, same sequence for every round/client), recording QPC just before `SendInput`.
   Before each press it parks the OS cursor at the desktop centre and syncs it (absolute move + net-zero
   wiggle), and it checks the client window is foreground.
4. Offline: onsets are the first frame ≥ baseline + 2 % of (peak − baseline) in the mono capture
   (baseline = median |x|); events kept at ≥ 15 % of peak. Each press takes the first unused onset in
   [press, press + 250 ms]; presses without one are misses, counted per round. Percentiles are
   nearest-rank over the raw samples, which are kept in the JSON.
5. osu-rs rounds end with a `WM_CLOSE` to the client window so its diag file (Tier 1 `audio_latency`)
   flushes; the residual Tier2 − Tier1 is reported in the JSON.

## The test map (built by the script into the out folder)

Circles every 600 ms, OD 0, CS 0, HP 0, on a 30 px ring around playfield centre (golden-angle steps),
Normal sample set. Details that matter:

- **Ring positions, not one spot.** Circles stacked on one spot get legacy stack offsets; in shake-down only
  the last ~8 objects were then hittable in osu-rs. Scattered positions inside the CS 0 hit radius of the
  parked centre cursor cannot stack and cannot miss on aim.
- **Silent audio + anchor click.** Nothing else sounds in gameplay, so a threshold detector is exact and
  the same for both clients. Music volume is therefore matched at 0.28 (osu-rs flag / portable `game.ini`
  default) instead of muted; the anchor needs the music path.
- **Same hitsound both sides:** the built-in Argon skin (`--skin argon`; lazer `game.ini` Skin set to the
  Argon GUID `cffa69de-…` for the round, restored after). osu-rs reads
  `Samples.Gameplay.Argon.normal-hitnormal.wav` from `.assets/lazer` (its SHA-256 is recorded in the JSON);
  lazer's side is its embedded Argon resource. Leading silence in the file shifts both clients' Tier-2
  onsets equally (common-mode).
- 4 warm-up circles are pressed but excluded from the statistics (start-of-play transients).

## Rig self-checks (run first, every session)

- **Direct play:** 24 short bursts queued via winmm `waveOut` at recorded QPCs (one warm-up, jittered
  intervals), measured in the same loopback capture. The median is that player's path delay; the spread
  (p95 − p50) is the rig's repeatability floor.
- **Planted shift:** every capture is re-analysed shifted by exactly 10.000 ms; reported deltas must move
  by 10.000 ± 0.05 ms (detector exactness, offline).
- **Silence:** zero onsets on synthetic silence and on between-burst slices.

Comparative error to quote: planted-shift recovery (±~0.01 ms observed) + direct-play spread; packet-QPC
semantics and the shared engine are common-mode between the two clients and cancel in the comparison.
If the two p50s land within that error, say so plainly (audio-study-b section 8).

## Session results (2026-12-10, this PC, shared mode, default endpoint at 48 kHz float)

osu-rs: `loopback-session2-osurs/audio-loopback-results.json` (3 rounds × 100 presses, interleaved order
osu-rs only in the rerun; the combined session's osu-rs rounds failed on the consumed-.osz bug fixed by
staged copies — see the file history in git). Lazer: `loopback-session1/audio-loopback-results.json`
(3 rounds × 100 presses attempted; branch stopped, see below). Rig check (in session1's JSON): direct-play
24 bursts p50 12.25 ms, p95 − p50 = 0.06 ms; planted 10 ms shift recovered within ±0.011 ms; silence clean.

| client | n matched / attempted | missed | p50 ms | p95 ms | p99 ms | max ms |
|---|---|---|---|---|---|---|
| osu-rs | 300 / 300 | 0 | 9.73 | 10.88 | 11.10 | 11.20 |
| lazer | 0 / 300 | 300 | — | — | — | — |

Per-round osu-rs p50: 9.80 / 9.69 / 9.82 ms (no drift). Tier-1 residual (osu-rs, same plays):
Tier2 p50 9.73 − Tier1 total p50 8.30 = **+1.43 ms** (mix p50 1.5, device p50 6.65 of
"Windows-reported"; device block: WASAPI IAudioClient3 shared low-latency, period 2.667 ms / 128 frames,
buffer 5.833 ms, stream latency reported 0.0 ms). So Windows' figure + the measured input/game segments
understate the loopback press-to-onset by ~1.4 ms on this rig (SendInput→raw-stamp segment + attack
definition + any device under-report; common-mode items are not separated).

**Lazer branch stopped (shake-down gate failed):** in 3 rounds the anchor click was detected correctly in
the loopback capture (e.g. round 1: onset at 35.36 s = anchor frame) and menu/loader sounds are present,
but none of the 300 synthetic Z presses produced a hitsound onset. SendInput presses are therefore not
being judged as gameplay hits by this lazer build on this setup (cause not isolated in the time available:
SDL3 keyboard delivery vs cursor confinement are the leads; a screenshot without presses showed the cursor
centred on a circle). Per audio-study-b §6 the fallback is the Tier-3 physical actuator. No lazer latency
number is claimed.

Rig error estimate: detector/planted-shift ≤ ±0.05 ms, direct-play spread p95−p50 ≈ 0.06 ms; packet-QPC
semantics and the shared engine are common-mode. Comparative error ≈ ±0.5 ms claimed conservatively —
the osu-rs p50 above is a single-client number from the rerun, not a comparison.

## Limits

- Synthetic presses skip the key switch/USB/debounce segment (Tier 3's job).
- Shared mode only; exclusive mode gets Tier 1 (+ Tier 3) only.
- Loopback delivers no packets while the shared engine idles (no render stream): captures during gameplay
  are continuous because both clients render throughout; before gameplay the capture timeline has gaps,
  which the packet anchors span by interpolation only outside the pressed window (not used there).
- Lazer is driven by keyboard/menus; if it does not reach gameplay (sign-in panel, screen reads black,
  another `osu!.exe` running), the round fails loudly in the JSON instead of being skipped silently.
- The osu-rs run uses `--no-fail-practice` (HP 0 map + all-hit presses makes failure a non-event either way).

Unit tests for the pure parts (detector, percentile, frame mapping, planted shift): `test_audio_loopback.py`.
