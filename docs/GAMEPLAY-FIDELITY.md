# Does Pure feel like lazer?

The first milestone is one familiar map that feels right with the same setup and offset. Keep Pure
and Practice on one engine. Leave new features, major rewrites and speculative FPS work on hold.
A reproducible hitch, missed report or extra delay is a reason to investigate performance again.
Gameplay fidelity can justify a measured cost. Keep menu responsiveness and the T14 in the checks.

## What we can test automatically

Use the [differential runner](../tools/differential/README.md) with the versions in
[upstream.lock](../reference/upstream.lock). A pass applies only to the cases tested.

| Check | What it covers | What is still open |
| --- | --- | --- |
| Recorded play with `--trace` | Cursor, effective buttons and tracked sliders at every replay pass, plus judgment order, time, score and health. A separate test generates the pass schedule. | Live devices and presentation |
| Simulated devices in headless lazer | Live keyboard and pointer dispatch, slider handoff, a brief excursion, strict tracking and the OD5 grade boundary. Normal and Strict Tracking at 240, 576 and 1,000 updates/s. | Driver buffering, a physical tablet and every other map or mod |
| Rust input and sound tests | The press that raised a result, its queued sample layers, their first fake mixer callback and the next render submission | Speaker output, scan-out and a player's perception |
| Edition tests | Loading an extended profile, practice shortcuts, replay extras and the extra analysis worker. Both editions preserve ordinary replay frames. | The binaries still share code and resources. Audit the package before release. |

## Timing choices in the comparison

The normal launch judges at the event timestamp. The private `--lazer-input-timing` comparison
delivers keyboard reports before pointer reports at the previous completed gameplay time. A key
can hit a head immediately. Continuous slider tracking and spinner updates advance on the update.
Swapping keys within the same update must preserve a hold if the final input still tracks.

In Pure this clock follows the multi-threaded update targets from the pinned framework, up to
1,000 Hz. The draw limiter and playback speed are separate inputs. On Windows with raw input,
DX12 and Vulkan can wait for a surface image on a worker while the game services update deadlines.
Rendering still occupies the main thread. After a long stall only the final 64 ticks run at full
resolution, with earlier time handled by the judge's ordinary catch-up steps. Check
`coalesced_ticks` when interpreting a run. Replays use their recorded timing. The comparison flag
does not change the saved offset or frame limit.

## One script, three circles

The [device script](../tools/differential/live-reports.json) tests three OD5 circles. The table
uses the 1,000 updates/s capture, with offsets rounded to 0.001 ms. The comparison mode in Pure
matches the headless lazer player here. Both runs use the same reports.

| Report sequence | Pure with event timestamps | Lazer and Pure with update timing |
| --- | --- | --- |
| Move off the first circle 0.375 ms before pressing Z | Miss | Great at +49 ms |
| Move onto the second circle, press X, then click | Great at +0.625 ms on X | Great at +49 ms on the click |
| Keep still and press Z 50.125 ms late | Ok at +50.125 ms | Ok at +50 ms |

At 576 updates/s, the last press uses the preceding update at +48.611 ms and scores Great.
The OD5 cutoff is inclusive at +49.5 ms. These are deliberate boundary cases. They show how
two clients can read the same input differently. They do not measure the frequency in real play.

## Short private playtest

1. Use the same local difficulty, skin, input mapping, frame limit, display mode and refresh rate.
   Leave the offset fixed. Record which version of lazer was actually used.
2. Play the opening 20–40 seconds in lazer. Try the two unlabeled Pure variants, then reverse
   their order. Start with No Mod. Stop if the setup changes or focus is lost.
3. Before revealing the variants, record **closer to lazer**, **tie** or **unsure**. A single
   example like “second slider after the break” is useful. Aim, taps, slider holds and pacing
   are separate observations. Silence isolates the visual and input comparison.
4. If a difference repeats, keep the map time and private diagnostics. Compare the first differing
   event. Repeat on a familiar stream, wide jumps, slider repeats and a retry. Check sound separately
   in a player-controlled session. A successful muted run leaves audible timing open.

Keep raw logs local. The optional [summary](../tools/differential/input_trace.py) omits paths,
map names, coordinates and key names. Before a wider test, use a private group of experienced
players with their consent. Ask the same question before showing them any numbers.

## Decisions before changing defaults

- Keep a repeatable gameplay mismatch open even after a green automated run. Resolve it with a
  small reproducer, a failing test and a rerun against lazer.
- Check both desktop and T14 under matched conditions. Compare frame gaps, CPU use and
  presentation timing with the current build. Keep queue depth one while the laptop's display
  timing and player feedback are outstanding.
- Confirm the player would choose Pure for ordinary offline play. Recheck audio, input,
  retries, ordinary replay playback and settings isolation before proposing a default switch.
- Keep the [release checklist](LAZER-FIRST-RELEASE.md) separate. Public packaging and distribution
  still require approval.
