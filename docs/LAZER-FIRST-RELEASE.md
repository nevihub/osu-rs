# A lazer-first public release

Approved direction, 2026-12-22. The first private comparison build is in progress. Public release still needs separate approval.

**Current priority, 2026-12-27.** Follow the [gameplay fidelity checks](GAMEPLAY-FIDELITY.md). The
measure of success is choosing Pure for ordinary offline play. A checklist percentage or a higher
uncapped frame rate cannot establish that.

## Trying the private build

Build with `cargo build --locked --release -p osu-app --bin osu-pure` on a development host. The existing `osu-app` remains the default. The new binary uses the same engine with the edition fixed at startup. On Windows it keeps settings, scores and replays under `%APPDATA%\osu-rs-pure`. It can read the installed lazer configuration on first launch. Without an imported display preference it starts windowed at twice the monitor refresh rate. The existing updater is disabled in this binary.

For a first comparison, open the same local map in lazer and osu-pure. Record the section where the difference is clearest. Check the actual skin, offset, audio device, frame limiter and display mode before repeating. Leave the original install in place for comparison.

For Windows input comparisons, run [play-pure-vulkan-lazer-timing.cmd](../play-pure-vulkan-lazer-timing.cmd) or pass `--lazer-input-timing` to either client. This uses the previous completed gameplay update for live presses, releases and movement, with keyboard events processed before mouse events in that update. A press and a movement in one update may therefore hit at the previous cursor position. Raw Input can still collect the events. The normal launcher keeps event timestamps, and replay playback always keeps the recorded times. The key overlay counts a click on the orange resume target while the judgement system blocks it from hitting the object behind it. The comparison mode changes no saved setting or audio offset. Matching the sampling rule does not synchronise the two clients’ frame schedules.

With the flag, Pure also schedules live updates separately from drawing. Practice keeps the existing draw cadence. Pure skips the Practice replay analysis worker and keeps the frames for lazer's built-in overlay. Both binaries still link extended code and share resource caches. Build-time dependency isolation, parity checks and release packaging remain open. No public download or update channel is configured for this target.

**First milestone — one familiar map feels right.** A player can switch from the pinned lazer build to Rust, play the same difficult section, retry and finish without having to adjust aim, tapping or offset. A repeatable difference a player can feel blocks progression even when every existing comparison passes.

## What the public build promises

Proposed scope is **offline solo osu!standard** against ppy/osu 2026.1203.0 and osu-framework 2026.1124.0 from [the lock file](../reference/upstream.lock). Freeze those versions through the candidate. Publish the exact scope and omissions. A full port of the GitHub repository would also entail other rulesets, editor, online systems and more. That is a separate scope decision.

| In the first build | Deferred |
| --- | --- |
| Lazer menu, local imports, song select, mods, loader, gameplay, results, settings and ordinary replay playback | Stable screens and controls, custom replay analysis and practice from a replay |
| Lazer skin behaviour, including how lazer displays legacy skins | A separate Stable presentation |
| Lazer's own rate and difficulty mods, retry, bindings and offset settings | Extra speed and offset keys, seek, loops, custom overrides and practice overlays |
| Local library, packaging, updates and private test instrumentation | Mirror downloads, embedded skin browser, extra player-facing diagnostics |

Use upstream behaviour to decide borderline cases. Before calling the route one-to-one, inventory the exclusions in [the current scope](LAZER-PORT.md) and [decisions](DECISIONS.md). Restore missing upstream behaviour on the promised route or narrow the public claim explicitly. Include Fun mods, disabled overlays during play, frame and window defaults, changed-rate audio, intro flash and missing effects in that review. Keep comfort changes in the existing build. Document any retained exception in the public build.

## Make a separate build without maintaining two game engines

1. Preserve the current development build and record its revision, local changes and settings before any split. Pause new extras. Use a short-lived integration branch for the split once approved.
2. Build two app targets from one workspace. Give the public target only upstream screens and actions. Keep extras behind explicit opt-in dependencies in the development target. Move one feature at a time, starting with practice hotkeys and Stable routing. Share the clock, input, judgement, audio and renderer. Fix shared bugs once.
3. Give each target separate settings, scores, cache, install location and update channel. Keep lazer data read-only. Verify side-by-side launch, update and rollback with disposable profiles. Never silently convert an existing install.
4. In CI, build each target separately. Check the public package's dependency list, menus, bindings, command line, saved options and replay entry points. Try loading a copy of an extras-enabled profile. No extra action should activate. Only the public target enters the initial release workflow.

## First investigation, before a large refactor

Capture the existing build now so the split cannot erase the symptom. Repeat the same comparison after isolation. If both Rust builds feel off in the same way, investigate the shared path first.

1. Pick a map where the difference is obvious. Record a 20–40 second section and the player's words before guessing why. Add a stream, wide jumps, slider repeats and a break or retry as controls. Start with No Mod at 1×.
2. Compare fresh defaults first, then match monitor, resolution, display mode, refresh, frame cap, sync, input device, sensitivity, skin, audio device, buffer settings and offsets. Use the same map bytes. Alternate order across three paired runs. Leave offsets fixed. Record whether the difference follows the defaults, a particular section or the client.
3. Feed identical timestamped presses, releases and cursor positions through both clients' gameplay paths. Compare the first differing object, hit error, result, combo, slider tracking and final score. Repeat with uneven frame intervals. Replay agreement alone cannot validate live device input.
4. For live play, align input arrival, cursor sample, song clock, judgement, hitsound submission and frame presentation on one timeline. Compare median and 95th/99th percentile delays, missed frames and drift over the map. Use external capture if needed to verify actual light or sound. Software timestamps alone cannot prove what reached the player.
5. Compare motion around the same inputs, including cursor trail, approach circles, hit feedback and slider follow. Inspect consecutive frames at native refresh and review at normal speed. Repeat with the player's usual skin and mods after the default case.

| Observation | Next check |
| --- | --- |
| Same input, different result | Find the first divergence in event order, clock conversion or object state. Add a failing upstream comparison before fixing it. |
| Same results, tapping sounds late | Separate music drift from key-to-hitsound delay. Check start, retry, resume and rate changes. |
| Aim feels heavy or uneven | Compare cursor sample age and displayed frame intervals during jumps and dense sections. |
| Difference disappears with matched settings | Change one default at a time and repeat the original section. |

Record build IDs, hardware, settings, section, run order, player notes, first divergence and before/after evidence for each fix. Measure repeatability with lazer against itself before setting timing tolerances. Freeze those tolerances before evaluating the candidate. Optimize only demonstrated bottlenecks and rerun correctness and motion checks after each change.

## Windows comparison on 2026-12-22

Private Pure build `93278b08` (SHA-256 prefix) and portable lazer 2026.1204.0-tachyon ran on the same RTX 2060 desktop in 1920×1080 borderless mode. The reference source pin is 2026.1203.0. Both profiles requested MathiTuna, cursor size 0.69, automatic resizing off, raw input and 1× sensitivity. Pure used a 1000 fps cap and lazer used Unlimited. The temporary Pulsedelta chart had SHA-256 `e1baf77155365f051557995c3b2c32dd395fcdf4bb78f1f5cf458e6a2e58774b`.

The desktop harness used 24 relative mouse steps of ±115 counts during the empty lead-in. It timed the first completed GDI capture in which the pink pixel centroid moved at least halfway. Median capture completion was 6.69 ms in lazer and 3.42 ms in Pure. Settled travel ranged from 114.8 to 115.0 px in lazer and measured 115.0 px in Pure. This is one scripted run per client. Capture overhead, scheduling and monitor scan-out prevent a physical latency conclusion.

The median settled pink pixel count was 381 in lazer and 250 in Pure. **STRONG** — the chart has no background. Live Pure skipped background upload, while lazer's `BeatmapBackground.load` uses `Backgrounds/bg1`. The 3000 ms sample is inside the opening break (first object at 7800 ms, gameplay starts at 5800 ms). With break lightening enabled even 100% dim leaves 30% brightness behind the translucent cursor. Live Pure now uses the same fallback as its offscreen renderer. Cursor size and input sensitivity are unchanged.

**PROVEN in the offscreen control** — on the Mac mini, render the same chart at 3000 ms with MathiTuna's cursor and blank trail, particles suppressed, 1920×1080, no blur, 100% dim, size 0.69, auto size off. Hold replay positions at `(256 + dx / 2.25, 184)` for dx of −115, 0 and +115. Count pixels in the central 480×200 rectangle with R > 224, B > 143, G < 202 and B > G. Disabling break lightening gives 252/252/252. Enabling it gives 379/384/382 against the original Windows lazer 374/381/381. Centroids agree within 0.2 px per axis after rounding to tenths. This isolates the effect of the backdrop.
**PROVEN for the settled cursor on Windows** — repeated the muted Pulsedelta comparison with Pure `b460a00a` and portable lazer on the RTX 2060 at 1920×1080. Both produced 374/381/381 pink pixels at left/centre/right. All 24 paired steps matched in count, bounding box (39×39) and centroid rounded to 0.1 px. The original 250-pixel result is resolved. The scripts used different startup markers (lazer entering SoloPlayer and Pure logging its first gameplay frame), so the later background fades cannot be compared by elapsed time alone.

The first completed capture showing at least half the requested movement had a median of 4.86 ms in lazer and 3.33 ms in Pure. Nearest-rank p95 was 6.81 ms and 9.33 ms respectively. These 24 observations per client include desktop capture delay. The slower tail in Pure is a **LEAD** for repeat measurements, with no conclusion about physical latency. MathiTuna has a blank trail, so this comparison does not verify continuous trail rendering.

For sound, a 1 kHz reference burst anchored identical jittered presses 600 ms apart. An in-memory 48 kHz WASAPI loopback measured key injection to output onset, excluding four warm-ups. Pure matched 30/30 Z presses with median 9.38 ms and p95 10.85 ms. The 10 ms planted-shift control passed. Lazer matched 0/30 Z presses. That run supplies no latency estimate. Do not compare loopback times to the client's earlier device-delay estimates or apply a calibration offset from them.

The follow-up enabled mouse buttons in the portable copy only. Lazer matched all 30 measured clicks, median 14.22 ms, p95 18.01 ms. The 10 ms planted shift passed. Both successful runs used the same chart, tone and output detector. The 4.85 ms median difference includes mouse versus keyboard routing. It does not establish an engine-only difference. The portable settings were restored. No raw output recording was retained.

### Investigating the slow cursor captures

**PROVEN for the instrumented Windows run** — temporary build `827fbf11` added in-memory QPC timestamps to Pure `b460a00a`. The muted Pulsedelta variant extended the empty lead-in to fit 200 scripted ±115-count steps. Ten blocks of 20 alternated between GDI capture and no capture on the RTX 2060 at 1920×1080, borderless DX12 Immediate, frame latency 1, 1000 fps cap. All 200 steps had exactly one recorded move and a successful present. The probe wrote its buffered timestamps after the movement sequence.

| Time from injection (ms) | Median | Nearest-rank p95 | Max |
|---|---:|---:|---:|
| CPU present return, 100 control moves | 0.706 | 1.396 | 1.765 |
| CPU present return, 100 captured moves | 0.557 | 1.036 | 1.300 |
| GDI capture showing movement, same 100 moves | 3.365 | 5.991 | 10.140 |

The first capture saw 88 of 100 moves. On step 95 the CPU returned from present at 1.232 ms. The second capture started at 5.016 ms and took 5.124 ms. Even the last capture alone can account for several milliseconds of apparent response time. GPU completion, desktop composition and physical scan-out remain unmeasured. The capture loop changes the phase of input relative to frame delivery, so the difference between groups does not establish that capture improves latency.

Use `python tools/bench/cursor_timing.py <probe-directory>` with the temporary probe's `frames.json` and `visual.json`. Compare matched CPU and capture times before attributing slow observations to the game's input queue. The ordinary build does not record these files.

### GPU and display timing on Windows, 2026-12-22

**PROVEN for this pair of traces.** One muted run each of portable lazer (D3D11, Unlimited) and Pure `b460a00a` (DX12 Immediate, 1000 fps cap) on the RTX 2060, 1920×1080 borderless at 279.86 Hz, MathiTuna and the original Pulsedelta chart. Both used Composed Flip with tearing disabled. The 144 relative mouse steps alternated +115, −115, −115, +115 every 50 ms, starting about 1.9 seconds after each client's gameplay marker. A single cursor check preceded movement. No GDI capture ran during measurement. The markers differ between clients, so the windows cover similar lead-in and opening objects without exact song-clock alignment.

Capture command for each executable was `PresentMon.exe --process_name <exe> --session_name <unique> --output_file frames.csv --qpc_time_ms --no_console_stats --set_circular_buffer_size 16384 --terminate_on_proc_exit --timed <88 or 43> --terminate_after_timed`. Filter by game PID and CPUStartQPCTimeInMs in the first 7150 ms starting at the first injected move. PresentMon 2.6.1 warned about short-lived or other-account process lookup. Both game PIDs matched, each with one swap chain, monotonic timestamps and no reported event loss or overflow. The initial lazer file read hit a lock until the timed trace closed. Both complete files were then analysed. Consecutive displayed timestamps reconstructed from CPU start + MsCPUBusy + MsUntilDisplayed agree with MsBetweenDisplayChange within 0.0001 ms.

| Duration in ms, median / nearest-rank p95 | lazer | Pure |
|---|---:|---:|
| GPU busy, all presents | 0.378 / 0.689 | 0.376 / 0.694 |
| Present to GPU completion, all presents | 0.457 / 1.326 | 0.347 / 0.709 |
| Present to GPU completion, displayed frames | 0.412 / 0.487 | 0.305 / 0.362 |
| GPU completion to display event, displayed frames | 7.685 / 8.089 | 7.677 / 8.182 |
| Present to display event, displayed frames | 8.085 / 8.449 | 7.977 / 8.498 |
| Between display changes | 3.573 / 3.595 | 3.573 / 3.598 |

Of 7015 lazer presents and 7140 Pure presents, 1997 and 2001 respectively had display timestamps. Compute the post-GPU interval per displayed frame as MsUntilDisplayed minus MsRenderPresentLatency before taking percentiles. Three lazer display intervals exceeded 1.5 refresh periods (maximum 7.171 ms), versus zero in Pure (maximum 3.664 ms). This short comparison cannot establish a sustained advantage. MsAllInputToPhotonLatency was empty. Display events cannot establish which frame first showed a movement, panel scan-out or pixel response. Do not add these numbers to separate CPU measurements to estimate input-to-photon latency.

### Presentation mode comparison, 2026-12-22

**PROVEN for these traces.** Reused the DX12 borderless baseline above, then ran the same Pure executable once per remaining configuration. Each temporary profile requested 1920×1080 at the desktop refresh, with a 1000 fps cap, Immediate and latency 1. The new runs set `WGPU_BACKEND` per process and omitted the pre-movement GDI check. The client log confirmed the backend. All 144 steps completed in each run. The same PID and time filters yielded one swap chain per run, monotonic timestamps and no reported event loss. A file transfer may have overlapped the start of the Vulkan borderless run.

| Requested mode | Presents / displayed | Present to display median / p95 (ms) | Median after GPU completion (ms) |
|---|---:|---:|---:|
| DX12 borderless | 7140 / 2001 | 7.9767 / 8.4976 | 7.6771 |
| DX12 fullscreen | 7136 / 2001 | 7.9775 / 8.5393 | 7.6810 |
| Vulkan borderless | 7127 / 1999 | 8.1768 / 8.8166 | 7.6969 |
| Vulkan fullscreen | 7138 / 2001 | 8.1792 / 8.7895 | 7.7040 |

PresentMon reported Composed Flip and AllowsTearing = 0 on every measured present. The fullscreen request did not produce independent or legacy flip here. The post-GPU median stayed near 2.15 refresh periods in every case. This interval includes waiting for the display event and cannot establish an exact frame queue depth. Keep DX12 first. For a follow-up, verify the game client bounds against the active output and check for overlapping windows during play. Require a measured improvement before changing presentation policy.

### Independent Flip investigation, 2026-12-22

**PROVEN for the two DX12 borderless traces.** Used the extended empty lead-in, removed the desktop DC and all GDI capture, and checked the client bounds and visible, uncloaked windows above Pure. The client matched DISPLAY1 at (0, 0), 1920×1080. No overlapping window was detected at the sampled points. PresentMon recorded Composed Flip exclusively across all 9,207 and 16,640 presents, including startup. Neither log reported event loss.

The first run stopped when the external topmost request failed after 144 steps. Its 6.8 s baseline ends 200 ms before the last CSV timestamp because the harness did not save step timestamps on failure. The temporary second build (`6557f183`) created the window with `WS_EX_NOREDIRECTIONBITMAP` and requested topmost from inside Pure halfway through 288 steps. The extended style changed from 0x240010 to 0x240018. The analysis omits the transition.

| Condition | Displayed frames | Present to display median / p95 (ms) | Median after GPU completion (ms) |
|---|---:|---:|---:|
| No desktop capture | 1,903 | 8.035 / 8.579 | 7.696 |
| No redirection bitmap, first 6.8 s | 1,904 | 8.012 / 8.568 | 7.680 |
| Same window topmost, 7.6–14.3 s | 1,875 | 8.002 / 8.536 | 7.687 |

**LEAD.** Both active outputs returned success with flags 0 from `IDXGIOutput6::CheckHardwareCompositionSupport`. The machine had `GraphicsDrivers\DisableOverlays=1`. Neither observation establishes the cause or rules out direct scan-out. No driver or Windows settings were changed. Without a confirmed independent flip interval these traces cannot quantify its benefit. The experimental window changes were excluded from the installed build.

**Follow-up on 2026-12-22.** With user approval, saved the original DWORD in `target/pure-vulkan/restore-DisableOverlays-20261222.reg` locally, removed only `HKLM\SYSTEM\CurrentControlSet\Control\GraphicsDrivers\DisableOverlays` and verified its absence. Fresh DXGI factories reported success with flags 0 and `SupportsOverlays` false on both outputs before and after removal. There was no restart or driver reset. The override is gone, but the live capability report did not change. Check the outputs again after the next normal reboot before taking a new PresentMon sample. No display latency improvement has been established.

### Temporary 1,500 FPS cap, 2026-12-22

**PROVEN for these traces only.** Pure rejects `--fps-cap` before gameplay. The successful retry used numeric `frame_limit: 1500` in an isolated profile with `osu-pure.exe --mute --osz <extended-chart>` and the PresentMon command above with a 25 s timer. Same b460a00a build, DX12 Immediate, latency 1, borderless, no capture. All 144 steps completed. PresentMon warned about process lookup but the PID matched, timestamps were monotonic and no event loss was reported.

Compare the first 6.8 s from the first move with the reconstructed 6.8 s no-capture baseline above. At caps of 1,000 and 1,500 the game submitted 6,790 and 9,799 frames (999 and 1,441 FPS). Both showed 1,903 frames via Composed Flip with zero intervals over 1.5 refresh periods. Present-to-display median / p95 / maximum was 8.035 / 8.579 / 9.921 ms and 7.940 / 8.088 / 10.461 ms respectively. The higher cap improved p95 in this sample but required 44% more presents. Keep the default unchanged pending repeat measurements. These timestamps do not measure input-to-photon latency.

### DXGI exclusive fullscreen probe, 2026-12-22

**PROVEN for one Windows run.** Temporary build `f7b3a2b4`, process-only `OSU_DXGI_EXCLUSIVE=1`, `WGPU_BACKEND=dx12`, temporary fullscreen profile at 1,000 FPS, `exclusive-pure.exe --mute --osz <extended-chart>`. Used the PresentMon command above with a 25 s timer. DXGI reported true after SetFullscreenState on entry and false on exit. The probe used wgpu Mailbox (Present with interval 0, flags 0) because Immediate requests ALLOW_TEARING, invalid in exclusive mode. The setting is experimental and off by default.

All 144 steps completed. Over 7,150 ms from the first step, one matching PID and swap chain with monotonic timestamps, no reported event loss and the usual process lookup warning. All 7,120 presents used Composed Flip. The 2,000 displayed frames had median / p95 / worst present-to-display times of 8.016 / 8.583 / 14.068 ms. One display interval exceeded 1.5 refresh periods. Median post-GPU time was 7.679 ms. Earlier DX12 fullscreen measured 7.978 / 8.539 / 10.945 ms and 7.681 ms post-GPU. The earlier run used the original chart and Immediate. The extended-chart borderless control over 6.8 s also gave a similar median (8.035 vs 8.014 ms exclusive). No evidence of reduced latency or direct scan-out. The trace does not identify what kept Windows composing.

### Early cursor redraw, 2026-12-22

**PROVEN for this pair only.** Temporary instrumented Pure build `3fe7b26f` ran once with `OSU_EXPERIMENTAL_MOTION_EARLY_REDRAW=0` then once with `=1`. Use `motion-pure.exe --mute --osz <extended-chart>` with DX12 Immediate, borderless 1920×1080, 1,000 FPS, raw relative input and MathiTuna on the RTX 2060. No capture or PresentMon. Each run buffered 20,000 frames. All 200 relative steps (±115 counts at seeded 59–71 ms intervals during the lead-in) matched one presented move each. Analyse with `python tools/bench/cursor_timing.py <probe-directory>`.

| CPU timing in ms, median / p95 | Off | On |
|---|---:|---:|
| Injection to present return | 0.828 / 1.331 | 0.687 / 1.187 |
| Dequeue to frame entry (signed) | 0.304 / 0.789 | 0.164 / 0.206 |
| Frame entry to acquire return | 0.006 / 0.220 | 0.082 / 0.477 |
| Move frame present return to next present return | 0.997 / 1.364 | 1.214 / 1.503 |

184 move frames used the experimental request path. Moves exceeding 1 ms to CPU present return fell from 64 to 27. Frame entries between first and last injection averaged 997 vs 998 FPS. The 0.5 ms p95 goal was missed. Keep off by default pending sustained motion and displayed-frame checks. The longer interval following movement could affect smoothness. These runs do not measure GPU completion, visible cursor onset, physical input or scan-out.

### Continuous cursor motion, 2026-12-22

**PROVEN for these four traces.** One muted Windows run per mode in table order. Same extended Pulsedelta lead-in, temporary DX12 Immediate borderless profile at 1,000 FPS, RTX 2060 and 280 Hz. No desktop capture or PresentMon. Instrumented build `8f09c50f` covered the first three runs. Direct draws on the event thread in about_to_wait, polling raw input for up to 1 ms. Temporary build `c6e76ded` also acquired before waiting and allowed 200 µs of extra deadline slack. Neither direct variant is installed. Each run buffered 20,000 frame records and matched 7,000 movements by order, signed horizontal delta, timestamps and cumulative drain count. Four blocks per requested rate, respectively 250, 500 and 1,000 movements per block. Run `python tools/bench/continuous_timing.py <probe-directory>` on each continuous trace.

| Mode | 250 requested | 500 requested | 1,000 requested | Actual high rate, reports/s | High rate under 0.5 ms | High rate p95 CPU present gap |
|---|---:|---:|---:|---:|---:|---:|
| Default | 1.001 / 1.286 | 0.831 / 1.327 | 0.792 / 1.371 | 963 | 312/4000 | 1.126 |
| Early redraw | 0.528 / 1.005 | 0.548 / 1.019 | 0.480 / 0.667 | 969 | 2770/4000 | 1.124 |
| Direct draw | 0.504 / 0.959 | 0.576 / 1.067 | 0.295 / 0.840 | 918 | 3533/4000 | 1.250 |
| Acquire before waiting | 0.360 / 0.956 | 0.526 / 1.032 | 0.300 / 0.878 | 930 | 3478/4000 | 1.222 |

Each rate column shows median / nearest-rank p95 in ms from injection to CPU present return for the first frame consuming that event. Multiple reports may share a frame. This does not establish which positions were displayed. The p95 goal of 0.5 ms was missed at every rate. At 250 and 500 reports/s early redraw widened the p95 CPU present gap from 1.302 to 1.367 ms and 1.318 to 1.418 ms. At the highest rate it retained approximately 997 FPS. The injector slowed most with direct draw, so do not treat these as identical 1 kHz hardware inputs. Keep early redraw opt-in.

### Adaptive timing exploration, 2026-12-22

**PROVEN for these instrumented runs only.** Same RTX 2060 continuous-motion protocol. The first adaptive build (`00902094`) reached 1.030 ms p95 at 934 reports/s. Shortening the wait and increasing the injector's final polling margin from 200 to 540 µs at 1,000 Hz reached 0.541 ms at 998.5 reports/s but dropped to 861 FPS during 250 Hz movement. The changed injector timing limits comparisons. Restricting the experiment to near-1 kHz movement (`36779cd2`) restored 998 FPS at 250 Hz. The high-rate p95 was 0.778 ms. For around 600 consecutive reports, frame entry stayed a full period ahead of the scheduled deadline but about 0.34 ms after dequeue. Expanding the allowed lead to two periods and changing the spin margin (`92ebc9e9`) produced 1.162 ms p95 with irregular injection at 987 reports/s. These settings did not meet the target.

With a busy-wait injector for the high-rate blocks only, the same two-period build reached 0.563 ms p95 at 998.5 reports/s versus 1.450 ms at 998.7 reports/s in its default mode. P95 CPU present gaps were 1.129 vs 1.268 ms. Timer wakes still delayed some reports. For all comparisons, use `python tools/bench/continuous_timing.py <probe-directory>` and retain all reports, including transitions into and out of adaptive timing.

### Sustained 1 kHz polling, 2026-12-22

**PROVEN for four traces only.** Instrumented Windows build `13efd059`, same DX12 setup and steady injector as above. Ran `poll-pure.exe --mute --osz <extended-chart>` with process-only `OSU_EXPERIMENTAL_MOTION_EARLY_REDRAW` set in table order. Analyse with `python tools/bench/continuous_timing.py <probe-directory>`. Each trace matched 7,000 reports across 20,000 successful frames. These rows cover the 4,000 high-rate reports per run, including startup of each sweep. Times in ms. Cores are approximate process CPU seconds per wall second across all Pure threads from GetProcessTimes, excluding the injector.

| Trace / mode | Reports/s | FPS | Injection to CPU present return p95 | Under 0.5 ms | CPU present gap p95 / p99 | Gaps >1.5 ms | Cores |
|---|---:|---:|---:|---:|---:|---:|---:|
| idle1 / 0 | 998.0 | 996.7 | 1.475 | 628 | 1.346 / 1.513 | 45 | 0.56 |
| poll1 / adaptive | 998.6 | 997.7 | 0.401 | 3945 | 1.047 / 1.088 | 10 | 0.97 |
| poll2 / adaptive | 998.2 | 997.7 | 0.420 | 3936 | 1.059 / 1.105 | 7 | 0.97 |
| idle2 / 0 | 997.9 | 996.4 | 1.420 | 846 | 1.236 / 1.547 | 62 | 0.48 |

All eight adaptive 1 kHz sweeps individually reached 0.384–0.454 ms p95. The first four gaps after each high-rate sweep peaked at 1.751 ms with adaptive timing. At 250 and 500 Hz, adaptive-mode latency p95 remained 1.268–1.317 ms. Lower-rate gap p95 varied from 1.327–1.361 ms versus 1.320–1.351 ms by default. The first 250 Hz comparison had 101 vs 64 gaps above 1.5 ms, the second 54 vs 45. No lower-rate pacing benefit established.

Keep adaptive timing off by default. It polls during sustained movement and costs about 0.41–0.48 additional logical cores at 1 kHz. This is synthetic motion during the lead-in. Physical mouse behaviour, loaded gameplay, GPU completion and displayed pacing remain unverified.

### Active gameplay and CPU use, 2026-12-22

**PROVEN for these instrumented Windows traces only.** Miracle Sugite Yabai (feat. shully) [Hard], 220 objects, MathiTuna, 1920×1080 DX12 Immediate borderless on RTX 2060 at 1,000 FPS. Used `<probe>.exe --mute --mods NF --osz <map.osz>` in isolated profiles. Started sweeps about six seconds after first gameplay frame. No autoplay or replay. Scripted horizontal movement and Z holds exercise normal input, object drawing and judgement, without trying to aim for a score. No Fail keeps the map running. Separate physical play, judgement accuracy and display timing checks remain necessary.

Each tapped run buffered 20,000 frames, with four repetitions of 250, 500 and 1,000 Hz sweeps, one second per rate and five 50 ms Z holds per second. All 7,000 moves matched. These rows cover the 4,000 movements at 1,000 Hz per run. Run `python tools/bench/continuous_timing.py <probe-directory>`. CPU is Pure process time divided by elapsed sweep time, excluding the injector. All latency and gap measurements end at CPU present return.

The initial direct wake prototype (`1686c3ac`) used WaitOnAddress. At 1,000 Hz it reached 0.459 and 0.479 ms p95 with Z taps at about 0.43 cores, but the first gap after stopping reached 12.058 ms. Replaced that wait with a raw input event and high-resolution one-shot timer. Both are local to the experiment. The first timer variant (`41f9480d`, 230 µs margin) still showed a 15.386 ms maximum gap in a separate 40-stop test. The next variant requested a 1 ms timer period while the experimental wait handles were alive and left 440 µs before the fallback frame target. An unavailable timer falls back to polling.

| Tapped trace / path | Reports/s | FPS | CPU cores | Latency p95 ms | Gap p95 / p99 ms | Worst stop gap ms |
|---|---:|---:|---:|---:|---:|---:|
| base4 / default | 997.7 | 996.3 | 0.577 | 1.473 | 1.260 / 1.408 | 3.341 |
| play3 / poll | 998.6 | 996.8 | 0.961 | 0.463 | 1.059 / 1.111 | 1.225 |
| play4 / poll | 998.8 | 997.0 | 0.957 | 0.448 | 1.053 / 1.117 | 1.214 |
| period2 / wait | 998.2 | 996.9 | 0.519 | 0.508 | 1.082 / 1.161 | 1.477 |
| period3 / wait | 998.7 | 998.1 | 0.473 | 0.465 | 1.066 / 1.134 | 3.767 |

With no taps, default / polling measured 1.297 / 0.455 ms p95 for the same high-rate sweeps. The wait runs with taps measured 1.345–1.364 ms at 250 Hz and 1.170–1.341 ms at 500 Hz. The adaptive schedule is intentionally inactive there.

A separate stress test used 40 bursts of 200 movements at 1 kHz with 40–50 ms rests and no taps. All 8,000 reports per run matched. The first gap after each burst had p95 / maximum of 3.049 / 13.532 ms by default, 1.229 / 1.239 ms polling and 1.706 / 2.232 ms waiting. Sustained p95 latency was 1.478, 0.469 and 0.488 ms respectively.

The waiting path saved about 48% of Pure CPU time versus polling during the two tapped 1 kHz comparisons, but missed 0.5 ms once and had less consistent stops. Keep both opt-in. Default and polling used `13efd059`. The waiting probe `20df5dd4` used the adaptive switch before splitting its selector into `OSU_EXPERIMENTAL_MOTION_EARLY_REDRAW=adaptive-wait`. The original `adaptive` selector retains polling. The final selector split was not re-benchmarked. No install or persistent settings change.

### Lower-CPU consistency, 2026-12-22

**PROVEN for this Windows sample.** Same active gameplay protocol, chart, skin and taps as above. Set `OSU_EXPERIMENTAL_MOTION_EARLY_REDRAW=adaptive-wait` for probe `3da54f08` and analyse each trace with `python tools/bench/continuous_timing.py <probe-directory>`. The waiting path removes the 60 µs delay after fresh reports, shortens the no-report target from 1,250 to 1,150 µs and arms the timer 540 µs before that target. The frame spacing and debt limits are unchanged. No change to default or polling timing.

| 1 kHz trace | Pure cores | Latency p95 ms | Worst sweep p95 ms | CPU gap p95 / p99 ms | Worst first gap after stop ms |
|---|---:|---:|---:|---:|---:|
| Prior wait period6 | 0.496 | 0.498 | 0.578 | 1.073 / 1.158 | 2.298 |
| Poll play6 | 0.941 | 0.445 | 0.466 | 1.051 / 1.111 | 1.203 |
| quick1 | 0.465 | 0.431 | 0.438 | 1.071 / 1.126 | 1.148 |
| quick2 | 0.558 | 0.785 | 1.265 | 1.119 / 1.296 | 1.195 |
| quick3 | 0.445 | 0.424 | 0.436 | 1.071 / 1.124 | 1.337 |
| quick5 | 0.480 | 0.461 | 0.480 | 1.075 / 1.155 | 2.053 |
| quick6 | 0.488 | 0.426 | 0.442 | 1.070 / 1.134 | 1.488 |
| quick7 | 0.496 | 0.506 | 0.548 | 1.084 / 1.180 | 1.408 |

All six tapped trials retained. At 998.1–998.6 reports/s, 20/24 individual sweeps and 4/6 runs cleared 0.5 ms. Of 24,000 moves, 22,796 were strictly under 0.5 ms. Pooled p95 was 0.5002 ms, mean CPU 0.489 cores and pooled CPU gap p95 / p99 1.080 / 1.175 ms. In quick2's second high-rate sweep, reports 201–400 spent a median 0.423 ms from render start to present return versus 0.250 and 0.253 ms at the same point in quick1 and quick3. Median dequeue to frame entry was only 0.005 ms there. The cause of the rendering slowdown is unresolved.

Separate 40-stop test quick4 reached 0.483 ms p95 overall but only 28/40 bursts individually cleared 0.5 ms. First gap after stopping p95 / maximum was 1.280 / 1.827 ms, better than the previous wait test and still behind polling. Sustained gap p95 was 1.080 ms. Keep this opt-in. Neither consistent sub-0.5 ms response nor equal pacing to polling is established.

### Windows renderer timing, 2026-12-22

**PROVEN for these Windows runs only.** Private [Vulkan launcher](../play-pure-vulkan.cmd) sets `WGPU_BACKEND=vulkan` and `OSU_EXPERIMENTAL_MOTION_EARLY_REDRAW=adaptive-wait` for one process. It uses the usual Pure profile. For adaptive timing select Lowest Latency, 1,000 FPS and high precision relative mouse input. Use the regular client to go back. To rebuild the comparison executable, copy the Windows release build of osu-pure to `target/pure-vulkan/osu-pure.exe`. No automatic backend change.

Same Miracle Sugite Yabai test as above. Ran `phase-pure.exe --mute --mods NF --osz <map.osz>` with the adaptive wait path, changing only the backend between trials. Instrumented binary `5bbc7bb1` buffers the renderer's five CPU phase durations and the logical processor indices at render entry and exit. Analyse using `python tools/bench/continuous_timing.py <probe-directory>`. Each distinct frame consuming motion contributes once to the render statistics. These are CPU submission and presentation costs, not GPU execution or display times.

| Tapped trials at 1 kHz | DX12 (stage1–3) | Vulkan (stage4–6, stage9) |
|---|---:|---:|
| CPU render median, µs | 243–245 | 157–159 |
| CPU render p95, µs | 297–299 | 199–238 |
| Submit median, µs | 133–134 | 91–92 |
| Present median, µs | 96 | 51–52 |
| Injection to CPU present return p95, ms | 0.417–0.425 | 0.336–0.405 |
| Worst one-second sweep p95, ms | 0.449 | 0.481 |
| CPU present gap p95, ms | 1.065–1.067 | 1.059–1.075 |
| Pure CPU cores | 0.449–0.476 | 0.527–0.586 |

Both backends cleared the latency goal on every tapped sweep in this batch. The previous DX12 slowdown did not recur at its original severity. Vulkan reduced the absolute cost of both calls, but the worst tapped sweep was slower and the variability remains. Earlier PresentMon data also showed slightly higher median presentation-to-display time for Vulkan. Keep this an experiment.

In the 40-stop test Vulkan (stage7) versus DX12 (stage8) reached 0.362 vs 0.468 ms p95 with 35 vs 31 individual bursts below 0.5 ms. First gap after a stop p95 / worst was 1.666 / 1.942 vs 1.618 / 2.751 ms. Short bursts remain less consistent than sustained motion.

### Short movement bursts on Vulkan, 2026-12-22

**PROVEN for these Windows traces.** Same map, 1,000 FPS, adaptive-wait and Vulkan Immediate as above. Run the instrumented client with `--mute --mods NF --osz <map.osz>`, then `python tools/bench/continuous_timing.py <probe-directory>`. Each trial contained 40 bursts of 200 relative movements at approximately 1,000 Hz and 40–50 ms rests. Count a burst only when its own nearest-rank p95 from injection to CPU present return is strictly below 0.5 ms. Include every report, even at startup.

| Probe and trials | Passing bursts | Worst burst p95 ms | CPU cores | Sustained gap p95 ms | Worst first gap after stopping ms |
|---|---:|---:|---:|---:|---:|
| Original 5bbc7bb1, control1–2 | 71/80 | 0.823 | 0.519–0.562 | 1.060–1.063 | 2.193 |
| Wait for one regular interval 861f217f, resume1/2/4/5 | 155/160 | 0.862 | 0.533–0.554 | 1.059–1.062 | 3.338 |
| Recover on restart e40c6108, jitter1/2/4/5 | 157/160 | 0.597 | 0.535–0.570 | 1.058–1.060 | 2.297 |

Only adaptive-wait remembers a confirmed rate for recovery. After three regular intervals it can tolerate 4 ms of jitter, or resume on the first report after a pause of at least 8 ms within 100 ms of confirmation. Reset clears this history. Frame spacing, lead limit and judgement timestamps are unchanged.

The final four runs had overall p95 of 0.336–0.341 ms. Individual misses were 0.5174, 0.5159 and 0.5969 ms. The separate 60-tap run jitter3 cleared all four one-second 1 kHz sweeps, worst 0.3532 ms. No physical display timing claim. The uninstrumented private build `7375d4b4` launched through the Vulkan launcher with MathiTuna and exited normally after a muted nine-second check. The previous comparison executable is backed up alongside it as `osu-pure-e45527c5.exe`.

### Recovery after late frames on Vulkan, 2026-12-22

**PROVEN for these Windows samples.** Same muted 40-burst protocol. In the three prior misses, input arrival was delayed by up to 2.09 ms before Pure received the report. Several subsequent frames started 825 µs apart while waiting to catch up. In adaptive-wait only, allow a 550 µs minimum interval when ordinary spacing would put frame entry more than 150 µs past the fresh report. Keep the frame cap and two-period lead limit. No change to judging. Use `python tools/bench/continuous_timing.py <probe-directory>` on each trace. Every 200-report burst includes its first movement and must have its own p95 strictly below 0.5 ms.

| Trials | Passing bursts | Pooled latency p95 ms | CPU gap p01 / p95 ms | Gaps below 0.6 ms |
|---|---:|---:|---:|---:|
| 825 µs original, prior1–4 | 145/160 | 0.394 | 0.810 / 1.073 | 67 |
| 550 µs, catch1/2/4/5 | 158/160 | 0.339 | 0.829 / 1.063 | 140 |
| 550 µs with high priority, catch6–9 | 148/160 | 0.371 | 0.766 / 1.073 | 203 |
| 650 µs, steady1/2/4/5 | 149/160 | 0.420 | 0.741 / 1.088 | 117 |

The last two original trials bracketed two further 550 µs tests. Original / revised cleared 72/80 vs 77/80, with 353 vs 263 late reports, gap p99 1.138 ms in both and 32 vs 79 gaps under 0.6 ms. Worst burst p95 rose from 0.900 to 1.205 ms in that comparison. No claim of equal pacing or perfect consistency.

All six normal-priority 550 µs burst traces combined (probe `5e23928c`) passed 235/240, pooled p95 0.3442 ms and mean 0.552 Pure cores. The separate tap check catch3 passed all four sustained sweeps. The private Vulkan launcher now uses clean build `9bfac79b`, verified with a nine-second muted gameplay launch. Previous executable saved alongside it as `osu-pure-7375d4b4.exe`. No priority override. These times end at CPU present return.

### Windows raw input timing during short bursts

**PROVEN in synthetic tests.** Run `python tools/bench/continuous_timing.py <probe-directory>` with the optional SendInput call timestamps and raw.json. Each muted Vulkan trial used 40 bursts of 200 relative moves at 1,000 Hz during gameplay. Delivery starts immediately before SendInput and ends when GetMessage returns WM_INPUT. Total time includes injector preparation and ends at CPU present return. The input thread can receive a report before SendInput returns.

| ShareX state | Trials | Delivery over 0.5 ms | Worst delivery ms | Bursts with total p95 below 0.5 ms | Frame gaps over 1.5 ms |
|---|---|---:|---:|---:|---:|
| Original process | reuse1, 2, 6 | 52/24,000 | 4.077 | 114/120 | 51 |
| Exited normally | reuse7, 8 | 0/16,000 | 0.394 | 79/80 | 4 |
| Restarted | reuse9, 10 | 0/16,000 | 0.187 | 79/80 | 8 |

**LEAD.** In reuse6 all 19 late deliveries overlapped more than a million ShareX CPU cycles during SendInput. Pure was already waiting for input. In reuse10 no call overlapped that much ShareX activity. Restarting cleared the symptom during retesting. The responsible component and long-term effect remain unknown. This test cannot measure physical mouse or display latency.

For the p95 samples in the two remaining misses (reuse8 burst 22 and reuse10 burst 23), 0.758 and 0.525 ms respectively elapsed after Pure dequeued the report. Investigate frame scheduling and rendering separately. Keep system and capture settings unchanged.

### Window thread placement experiment

The preceding raw-input probe (`b36957e8`) used a 650 µs recovery floor. Use `5e23928c` for the 550 µs control. Keep the original 150 µs recovery trigger. A 60 µs trigger passed 77/80 bursts in reuse17–18.

**PROVEN for the recorded runs only.** Windows Ryzen 5 5600X, Vulkan, 1,000 FPS, same muted chart and 40 × 200 synthetic movements per trial. Analyse with `python tools/bench/continuous_timing.py <probe-directory>`. Check `render_cpu_pairs` for actual placement. The setup log alone was misleading in reuse19.

| Configuration | Trials | Bursts below 0.5 ms p95 | Worst burst p95 ms | Frame gap p99 ms | Pure CPU cores |
|---|---|---:|---:|---:|---:|
| 550 µs control | reuse11–12 | 79/80 | 0.876 | 1.127–1.131 | 0.554–0.571 |
| Harness pinned window thread after warmup | reuse14–16 | 120/120 | 0.414 | 1.088–1.094 | 0.522–0.567 |
| Client pinned after first gameplay frame, 41359b72 | reuse21–22 | 79/80 | 0.808 | 1.098–1.111 | 0.540–0.577 |

Set `OSU_EXPERIMENTAL_WINDOW_CPU=8` only for a process-local trial on this CPU. This opts the window thread into logical processor 8 from the first gameplay frame onward, including later menus. Leave unset by default. All measured motion frames in reuse21–22 started and finished rendering on CPU 8. Exclude reuse23 because another game launched during measurement. The clean miss in reuse22 burst 23 included 514 µs from dequeue to frame entry at p95. **LEAD.** Investigate the cap deadline during recovery. A 1 ms entry interval alone cannot prove which scheduling condition held the frame.

### Reserving a frame for fresh motion, 2026-12-22

**STRONG from timing reconstruction.** In reuse22 burst 23, two frames went out without fresh movement. The next 109 reports waited close to the two-frame lead limit. When both the mouse and the frame limiter run at 1 kHz, a late phase can repeat on every report. Run `python tools/bench/continuous_timing.py --adaptive-wait <probe-directory>` on an uninterrupted 1,000 FPS trace. The analyser reconstructs the deadline from frame entries. It counts consecutive reports with at least 100 µs between dequeue and frame entry and an estimated lead within 20 µs of 2 ms.

Only the Windows `adaptive-wait` experiment changes. When no report is ready, wait 1.15–1.35 ms from the last report, reserving up to one frame for incoming motion. A fresh report interrupts the wait. After a confirmed 1 kHz burst stops, return the remaining lead in 250 µs steps instead of pausing for a single long frame. Keep the existing spacing limits, two-frame lead bound, frame cap and judgement timestamps.

**PROVEN for these Windows traces.** Same muted Vulkan Immediate gameplay on Miracle Sugite Yabai with MathiTuna. Each run included 40 bursts of 200 moves each. Include every movement in the nearest-rank p95 for its burst. The threshold is strictly below 0.5 ms from synthetic injection to CPU present return. CPU use is the client's process time divided by elapsed time during movement. Frame gaps are between CPU present returns. To pool runs use `python tools/bench/continuous_timing.py --adaptive-wait <directory1> <directory2> ...`. The tool resets the clock and starts a new burst for each trace.

| Trial group and probe | Passing bursts | Worst burst p95 ms | Pooled p95 ms | Moving gap p99 ms | First ten gaps after stop p99 ms | CPU cores |
|---|---:|---:|---:|---:|---:|---:|
| CPU 8 control, reuse26/29/32, `41359b72` | 119/120 | 0.9152 | 0.3414 | 1.1073 | 2.2293 | 0.575 |
| CPU 8 reserve only, reuse27/28/33, `cf6f113b` | 120/120 | 0.4130 | 0.3220 | 1.0959 | 2.0895 | 0.541 |
| CPU 8 reserve and gradual recovery, reuse35–37/44, `6a9be6a8` | 159/160 | 0.8102 | 0.3269 | 1.0952 | 1.6963 | 0.534 |
| Windows placement, reserve and gradual recovery, reuse39/41/43, `6a9be6a8` | 116/120 | 1.2797 | 0.3850 | 1.1391 | 1.9635 | 0.557 |

The control's longest estimated run at the lead limit was 44 reports. Neither CPU 8 revision had one. Windows placement reached eight. The first three CPU 8 runs with gradual recovery passed 120/120, but reuse44 burst 33 failed. In that burst 25 moves were in frames that took at least 250 µs to acquire, including 538 µs of the 810 µs p95 sample. Four bursts in reuse43 also failed, with delays in delivery, rendering and scheduling. Keep all five misses. Exclude interrupted traces and trials that overlapped another build, game or video encode.

### Acquiring the image during the wait

For Windows `adaptive-wait`, acquire the next image before a long input wait. Keep it local to one call and use the remaining wait for fresh motion. A new report may bring the deadline forward. Sample the clock and drain input before drawing as usual. In probe `bb0af26e`, entry records the start of the update after a prepared wait, so the entry-to-acquire column is zero on those frames. The injection-to-present measurement still includes any time spent waiting for the image after movement begins.

**PROVEN for these Windows traces.** Same chart, skin and burst protocol. The regular [Vulkan launcher](../play-pure-vulkan.cmd) uses Windows placement. The private [CPU 8 launcher](../play-pure-vulkan-cpu8.cmd) sets `OSU_EXPERIMENTAL_WINDOW_CPU=8` for this launch on the Ryzen 5 5600X. Only the window thread is pinned. Logical processor 8 is specific to this comparison, with no evidence it is the best choice on another machine.

| Placement and trials | Passing bursts | Worst burst p95 ms | Pooled p95 ms | Individual moves below 0.5 ms | Moving gap p99 ms | Full window gap p99 ms | CPU cores |
|---|---:|---:|---:|---:|---:|---:|---:|
| Windows, reuse47/48/50 | 114/120 | 0.7184 | 0.3662 | 23,691/24,000 | 1.1285 | 1.3945 | 0.536 |
| CPU 8, reuse45/49/51/54/55/56 | 240/240 | 0.3759 | 0.3026 | 47,712/48,000 | 1.0893 | 1.3765 | 0.524 |

The unpinned misses were six consecutive bursts in reuse50. In the CPU 8 runs the full window averaged 999.72 FPS, including the rests and ten frames after the last burst. The first gap after motion reached 2.020 ms at p95. The worst gap anywhere was 15.278 ms on the second frame after burst 39 in reuse51. That trace cannot distinguish an early acquire stall from a late wake. Keep this outlier in the full-window results.

An 80 µs earlier backup timer (`57ba7af7`, reuse52/53) passed 80/80 but took 0.554 cores versus 0.514 for the surrounding reuse51/54 pair. The first gap after motion was 1.706 vs 1.644 ms at p95. Keep the original timer. A separate CPU 8 Argon trial (reuse57) passed 40/40 with worst p95 of 0.3956 ms. In verify1, 60 Z taps accompanied 7,000 movements. All four 1,000 Hz sweeps passed with pooled p95 of 0.3189 ms. At 250 and 500 Hz, where the sustained timing path is inactive, p95 was 1.231 and 1.489 ms respectively.

### Preparing images only while a mouse report is expected, 2026-12-22

**PROVEN for this Windows sample.** Probe `bd670994` records image acquisition and the timer wake separately in `prepared.json`. In control reuse61 burst 21, a 1.198 ms sample spent 0.687 ms waiting for acquisition after raw input arrived. On a different frame in reuse64 acquisition took 3.205 ms. These traces cannot establish the cause of the earlier 15.278 ms gap.

The final adaptive wait prepares an image only for a deadline within 1.4 ms of the last mouse report. Later recovery frames keep the ordinary acquire order and leave the raw-input timer disarmed. The experiment still requires focused gameplay, relative input, Lowest Latency and 1,000 FPS. The comparison leaves the swap-chain latency at one frame.

Run the probe with `--mute --mods NF --osz <map.osz>` in a temporary profile. Set `PROBE_PREPARE_RESTS=1` on the timing probe only for the control. Use `python tools/bench/continuous_timing.py --adaptive-wait <trial directories>` per row. Same Miracle Sugite Yabai chart, 200 synthetic reports per burst at 1 kHz, strict 0.5 ms threshold. Frame gaps cover movement, the rests and ten frames after the last burst.

| Probe trials | Passing bursts | Worst burst p95 ms | Pooled p95 ms | Gap p99 / max ms | FPS | Cores during motion |
|---|---:|---:|---:|---:|---:|---:|
| CPU 8 control, MathiTuna, reuse61/64/67/70 | 156/160 | 1.1981 | 0.3212 | 1.3904 / 3.6037 | 999.85 | 0.518 |
| Windows placement, MathiTuna, reuse71/73/75 | 119/120 | 0.6986 | 0.3270 | 1.3937 / 2.7445 | 999.79 | 0.576 |
| CPU 8, MathiTuna, reuse62/63/65/66/68/69/72/74 | 320/320 | 0.4340 | 0.3079 | 1.3831 / 2.7862 | 999.90 | 0.544 |
| CPU 8, Argon, reuse76 | 40/40 | 0.4041 | 0.3461 | 1.4318 / 2.6134 | 999.93 | 0.579 |

Across the two final CPU 8 skin samples, 71,552 of 72,000 moves individually cleared 0.5 ms. The slowest move took 1.6972 ms. No repeat of the 15 ms gap was observed. In the four interleaved runs with whole-window CPU counters, process time divided by elapsed time including rests was 0.510 cores for the control (reuse67/70) and 0.513 for the revision (reuse68/69). There is no demonstrated CPU saving from the final guard. The first gap after motion in MathiTuna had p95 of 1.987 ms compared with 2.010 ms in the control.

In verify2 with 60 Z taps and 7,000 moves, all four 1 kHz sweeps passed. Pooled p95 was 0.3076 ms, worst sweep p95 was 0.3180 ms. The 250 and 500 Hz sweeps measured 1.2373 and 1.2514 ms at p95. All latency numbers end at CPU present return. Physical input, GPU completion and scanout are outside this measurement.

Both private launchers reached muted MathiTuna gameplay with the clean build `b02a2e14` in an isolated profile. The [CPU 8 launcher](../play-pure-vulkan-cpu8.cmd) logged mask `0x100`. The [unpinned launcher](../play-pure-vulkan.cmd) logged no affinity override. The original private build is backed up as `target/pure-vulkan/osu-pure-9bfac79b.exe`. Local per-burst summaries and build hashes are in `target/pure-vulkan/motion-timing-20261222.json`. The regular client and system settings are unchanged.

### Windows placement without a CPU pin, 2026-12-22

**PROVEN for this sample.** The [private Vulkan launcher](../play-pure-vulkan.cmd) uses `a60b1a1a`. The previous build is saved as `target/pure-vulkan/osu-pure-b02a2e14.exe`. The launcher opts into adaptive waiting, one extra swap chain image and slider pipeline preparation, and builds new UI mip levels in the frame encoder. The CPU 8 launcher remains a separate comparison. The ordinary client has no new launch settings.

The timing probe `666206be` adds timestamps and per-frame CPU numbers. It used the same muted Miracle Sugite Yabai [Hard] gameplay at 1,000 FPS, Vulkan Immediate, 1920×1080 borderless at 280 Hz. Each of nine runs had 40 bursts of 200 synthetic relative movements at 1,000 Hz, separated by 40–49.75 ms. The first eight used MathiTuna and the ninth used Argon. The private launcher smoke test and all nine probes checked the window thread, process and system masks before and after gameplay. Each was `0xfff`. The probe recorded rendering on 11 logical processors.

A burst passes if the 190th fastest movement of 200 takes less than 0.5 ms from the injector timestamp to CPU present return. This excludes physical mouse latency, GPU completion and scanout. The gap column includes the rests. CPU is the client's process time divided by elapsed motion time. The injection harness uses additional CPU.

| Sample | Bursts passed | Worst burst p95 ms | Pooled p95 ms | Gap p99 / max ms | FPS | CPU cores |
|---|---:|---:|---:|---:|---:|---:|
| Earlier unpinned, 71/73/75 | 119/120 | 0.6986 | 0.3270 | 1.3937 / 2.7445 | 999.79 | 0.576 |
| CPU 8, 62/63/65/66/68/69/72/74/76 | 360/360 | 0.4340 | 0.3159 | 1.3898 / 2.7862 | 999.91 | 0.548 |
| Selected unpinned, 164–172 | 360/360 | 0.4089 | 0.3254 | 1.3977 / 4.4684 | 999.86 | 0.608 |

In the selected sample 71,773 of 72,000 individual movements cleared 0.5 ms. The first movement cleared it in 227/360 bursts, with p95 of 0.6360 ms. The slowest single movement took 3.6075 ms. During motion there were 12 frame gaps above 1.5 ms versus 19 on CPU 8. The worst full-window gap and average CPU cost increased. Including rests, the selected build averaged 0.584 cores. These were separate runs with different background load. In `verify3`, 60 Z taps accompanied 7,000 movements. All four 1,000 Hz sweeps passed with pooled p95 of 0.3148 ms. The 250 and 500 Hz controls used ordinary pacing and measured 1.4869 and 1.4824 ms.

**STRONG from source.** The renderer can acquire the image during a short wait. A fresh report can interrupt the 1,350 µs fallback before it consumes the frame lead. When the usual 825 µs minimum spacing would hold back a fresh report, recovery can use 400 µs or 250 µs on resuming a recent burst. The 1 kHz eligibility check, two-period lead bound and long-run cap still apply. Legacy digits reuse decoded pixels in first-use order. Eager registration changed atlas placement and was rejected. If the frame builder rejects a scene, the renderer flushes pending UI updates separately.

**PROVEN in separate pre-restart PresentMon traces.** Runs 160/163 requested frame latency 1 and 161/162 requested 2. Both groups used Composed Flip. Across 16,000 moves per setting, acquisitions over 0.5 ms fell from 43 to 6. Displayed frames' `MsUntilDisplayed` p95 was 8.5738 and 8.5515 ms respectively. The earlier 89/96 versus 91/95 comparison went from 8.5879 to 8.5970 ms. No consistent display latency benefit was established.

**Follow-up kept separate.** Starting earlier in the song exposed first-use texture uploads. Reusing mapped staging memory passed 160/160 early bursts against 158/160 in an interleaved control. Four more early runs passed 160/160 with a worst p95 of 0.4950 ms. That revision's scheduled main sample (185–193) passed 357/360, with all misses retained. An unexpected system restart split this sample. The first four runs passed 159/160 and the last five passed 198/200. The motion data survived for run 188, but its stored CPU mask and whole-run CPU files were lost. Timing and system load differ across the restart, so the three misses cannot be attributed to the upload change. Keep that change in the separate local patch pending another comparison.

**Verification.** Both builds passed the 65 selected Windows checks. One cross-built test had a build-host Cargo path. Its test-only launcher checked the requested arguments and ran the Windows HUD example directly. The 15 MathiTuna pictures matched the earlier build byte for byte. A test-only path exercised inline mips in ten lazer scenes and retained five Stable controls. All 15 matched again. On the Mac, 1,988 tests passed plus seven separately selected measurements. The 35 Windows-only cases ran on Windows. Eleven Argon and eleven Aristia images matched controls with corresponding skin code. The Mac tree included unrelated skin changes. The private Windows build used the frozen comparison source.

Run `python tools/bench/continuous_timing.py --adaptive-wait <trial directories>` to aggregate the saved probes. Local evidence is in `target/pure-vulkan/motion-unpinned-20261222.json` and `target/pure-vulkan/unpinned-evidence-20261222/`. Extract `report-timings.zip` or `mapped-validation/mapped-upload-timings.zip` separately and run `python verify.py` with Python 3.10 or later. Neither replay launches the game. These are private test results. The release gates below still apply.

## When to propose shipping

- **Private comparison build** — the original complaint has a reproducible case or a documented repeat attempt. The isolated build passes the public-scope checks. Keep investigating any repeatable difference.
- **Release candidate** — identical input produces matching judgements and scores on the agreed corpus. Timing falls within the recorded bounds. The player confirms the original sections feel right in two separate sessions. All required oracle, real-setup, merge and performance checks pass without skips. Report speed separately from fidelity.
- **Public release proposal** — run [the installed-build playtest](PLAYTEST.md) with practice-only steps replaced by checks that extras are absent. Cover fresh install, local imports, full play, retry, replay, restart, update and rollback on each proposed platform. Include evidence, omissions, licensing and asset distribution review, known issues and a rollback plan. Request release approval before tagging or publishing.
- **After release** — proposed minimum of two weeks of active use with no unresolved reproducible gameplay, timing, crash or data-loss regressions. Quiet time without play reports does not count. Reintroduce one optional feature at a time in the development build, rerun the same comparisons with it disabled and enabled, and keep a clean public build available.

Run automated work on eligible development machines. Keep hardware comparisons on the same device per pair. Follow the current [machine guidance](MACHINES.md) and the user's desktop permissions.
