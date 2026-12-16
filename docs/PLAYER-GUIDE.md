# Playing osu-rs

[Downloads](https://github.com/nevihub/osu-rs/releases/latest) · [Practice keys](../README.md#practise-a-section) · [Replay controls](#learn-from-a-replay)

## First launch

- **Windows** — The installer runs without administrator rights. It registers osu-rs for `.osz` and `.osk` files and keeps your existing defaults. Unsigned builds may trigger a SmartScreen warning. The portable zip leaves file associations alone.
- **macOS** — Use the Apple Silicon build. The app is ad-hoc signed and has no Apple notarization. osu-rs looks in `~/Applications` and `/Applications` for `osu!.app`. For a custom location, set `OSU_RS_LAZER_DIR` to the app bundle or the folder containing `osu.Game.Resources.dll`.
- **Linux** — Extract the zip and run `./osu-rs` from that folder. The included README lists the required graphics, sound and window libraries.

Without a local copy of lazer, osu-rs downloads the game resources from NuGet on first launch and checks their SHA-256 hashes. See [privacy and code signing](CODE-SIGNING.md) for details about downloads and update checks.

## Maps and skins

Drop a beatmap pack (`.osz`) or skin (`.osk`) onto the game window to import it. osu-rs also reads your existing lazer library and stable Songs folder. Your plays stay local. For ranked play and multiplayer, use osu!.

To remove a pack you imported, right-click it in song select, choose **Delete** and hold the red button for half a second. This works only in the default osu-rs songs folder. To undo it, go to **Settings → Maintenance → Restore all recently deleted beatmaps**.

## Practise a hard section

Suppose you keep breaking combo on a stream halfway through a map.

1. Press `←` to go back five seconds. Press `[` a couple of times to slow the map down.
2. Tap `I` just before the stream and `O` just after it. The loop gives you a 1.5-second lead-in by default, measured in map time.
3. Check your misses, accuracy and timing after each repeat. A positive mean hit error means you’re hitting late.
4. Use `]` to build back up to normal speed. Press `P` to clear the loop.

If the map has bookmarks, use `Alt` + `←` or `Alt` + `→` to jump between them. Jumping outside the loop clears it.

### Start from a miss

On Results, click a time under **Practise a miss** to loop that part of the map. The arrows show more misses. Your score stays saved and the loop is unscored. This works after a play in either look. Older scores need a matching replay so the game can locate each miss.

The loop starts up to two seconds before the miss and ends about a second after it, with the normal lead-in. Press `P` to stop looping. After each repeat you’ll see how your accuracy and misses compare with the median of the previous runs. Press `Ctrl+J` for the ten most recent attempts, including the latest. Each map, section, speed and set of mods has its own list.

## Check your setup and compare practice runs

Press **Ctrl+J** during a manual play to open or close the consistency panel. The song keeps playing. The other shortcuts below work while the panel is open.

| Key | What it does |
| --- | --- |
| `Ctrl+K` | Save your current setup as the reference and start tracking from the next fresh attempt. Saving again replaces the reference. |
| `Ctrl+T` | Pause or resume tracking. Your existing runs and reference stay saved. |
| `Ctrl+Y` | Start the mouse test, switch axes, then finish. |
| `Ctrl+L` | Pin up to ten recent attempts as your personal baseline for this map or loop. |
| `Ctrl+G` | Jump back into the most recent matching loop, even after restarting the game. This turns the play into practice. |

**Try it on a familiar stream.** Save your setup on a good day. Mark about 30 seconds with `I` and `O`, play several complete loops, then pin them. Next time, choose the same difficulty, mods, speed and pitch mode. Open the panel and press `Ctrl+G`. Close it while you play, then reopen it to compare your latest attempts with the pinned ones.

The panel compares medians. Timing is your average hit error in real milliseconds for each attempt. Negative means early. UR measures how spread out your hits are. A dash means no timed hits. Check misses too, since missed notes have no timing error. A fresh baseline and recent attempts can overlap until you play more runs.

- **Max gap** is the longest interval between active game frames. **drop** means the audio engine reported an underrun during the attempt. Stream totals can include earlier plays.
- **diff** marks an attempt whose setup at completion differs from your current one. At the start of a play, osu-rs also checks your saved reference. Map offsets are compared only on the same difficulty.
- A timing shift alone cannot identify device latency. Try changing one thing at a time. The panel never adjusts offsets or Windows settings.

**Mouse test.** Enable high precision mouse input. Start near the centre of the screen and put a ruler next to your mouse. Press `Ctrl+Y`, move right a short measured distance, press it again, move down the same distance at a similar speed, then press it once more. Repeat if you touch an edge. X/Y compares the input distances. Each axis shows cursor pixels per input unit and the median and longest gaps between movement reports. Pauses count toward the gaps. The game cannot measure physical distance or diagnose a Windows setting from this test.

**Local storage.** Until you save a setup, loop comparisons stay in memory for the current play. Saving a setup enables full-map tracking and saves practice history across sessions. The client keeps the last ten completed attempts and a pinned set for each of the 32 most recently played map or loop combinations. Replays, autoplay, Relax, Autopilot and incomplete attempts after a seek or speed change are excluded. Mouse traces stay in memory. To reset the reference and history, close the game and remove `settings.practice-v1.json` beside `settings.json`.

## Learn from a replay

While watching a replay, `F8` jumps to the previous mistake and `F9` to the next one. Hold `Shift` to include 100s and 50s. Press `F6` to leave the replay and play the section around the nearest mistake yourself.

<details>
<summary>Compare two replays from the command line</summary>

Use the exact `.osu` difficulty you played and a local `.osr` replay. Leave out `--compare` for a single attempt.

```sh
./osu-rs --mute --osu "map.osu" --practice-report "first.osr" --compare "second.osr"
```

The report runs locally without opening a window. It checks the map hash and suggests up to three sections per attempt, prioritising misses and lost accuracy. Each section covers up to 15 seconds with at least 12 basic judgements. It shows both attempts side by side and excludes unplayed notes from unfinished attempts.

To try a suggestion, select the same difficulty in your library and use the reported times in milliseconds.

```sh
./osu-rs "song title" --pick 1 --loop 11000,21000 --loop-lead-in 400 --no-fail-practice
```

Here the loop runs from 11 to 21 seconds with a 400 ms lead-in. A note exactly at 21 seconds falls outside the loop. Use `--loop-lead-in 0` to start right at the first point.

</details>

## Show FPS

Press **Ctrl+F11** to cycle through **Off**, **Minimal** and **Full**. You can also search for **Show FPS** in settings. Both looks use the same saved choice.

**Minimal** shows the small FPS counter. Hover for frame times. **Full** replaces it with the detailed panel, including FPS, frame timing, memory and audio diagnostics. The `--stats` launch option starts with the full panel for that run.

## Music and volume

On the main menu, `F1` goes to the previous song, `F3` pauses or resumes it, and `F5` skips ahead. After five seconds, `F1` restarts the current song. In song select, use the media keys because `F1` and `F3` open Mods and Options.

Use `Alt` + scroll to adjust volume even if you’ve disabled the wheel during gameplay. The first notch opens the volume controls. **Master (window inactive)** controls the volume when you switch windows.

<details>
<summary>Use your own seasonal backgrounds</summary>

Create a `seasonal-backgrounds` folder next to `settings.json`. Put your images and an `index.json` file in that folder.

```json
{"ends_at": 1893456000, "backgrounds": ["first.jpg", "second.png"]}
```

Restart osu-rs after editing the list. **Sometimes** rotates the pictures until `ends_at` (Unix seconds). **Always** continues after that date, and **Never** uses your usual background. Only local filenames work.

</details>
