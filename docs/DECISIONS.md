# Settled user decisions

Settled decisions only, by date. Do not ask for these again. Where a line says revised, the later line replaces the earlier one.

## 2026-12-04

- osu-rs is a literal one-to-one port of osu!lazer for osu!standard: gameplay visuals and behaviour, and the UI.
- A stable look comes later behind a switch. Revised 2026-12-08: see that date.

## 2026-12-05

- The tablet area is on purpose: a 68 by 51 mm area stretched onto a 1920 by 1080 screen, lock aspect ratio off, for the user's muscle memory. Do not suggest fixing the aspect ratio. Tablet work supports non-uniform mapping.
- Stable work was deferred, with stable matched from the outside only. Revised 2026-12-08: see that date.

## 2026-12-06

- Render thread stays a setting, off by default, for lower visual latency. Revised 2026-12-09: the threaded renderer is deleted.
- Fun mods are not ported. They stay greyed out and unselectable in mod select. Other mods are ported.
- Functional testing starts with a scripted real-input harness: no model in the loop, UI elements found by tree name, real Windows input sent, saved settings and tree checked. An occasional exploratory computer-use pass with Sol 6.2 comes after that.
- A quiet-PC benchmark of osu-rs, lazer and stable, including starting stable and sending it keys, may run unattended overnight.
- Real key-press hit timing, using the Raw Input event time, stays on by default. Scores and replays made with it get a mark, because a hit on a judgement-window edge can grade differently from lazer.
- Other departures from lazer need a big gain and stay settings that are off by default, so the default stays one-to-one: faster screen changes, cheaper background blur, SDF text, seeded random backgrounds, audio choices.
- Quick retry keeps lazer's hold, so a long map cannot restart by accident. Do not propose instant restart with no hold.
- A simpler, faster UI layer is what the stable UI mode is for. The lazer layer is not rewritten for it.
- Lossy compression of game files is rejected. zstd for golden files is approved.
- In-game beatmap downloads use lazer's beatmap listing look, backed by a third-party mirror with no osu! login, and stay off by default. Never the official API with login.
- osu!lazer is not required. If it is not installed, download ppy's public resources package once on first launch and extract it. Never bundle ppy files in our download.
- Low-spec VM testing is on hold. Do not propose it again until the user asks.
- Code signing uses SignPath Foundation once the repo is public. Until then releases are unsigned and SmartScreen warns on first install.
- Git history cleanup before going public happens later, only when the user says go.
- The stats overlay was to look like lazer's FPSCounter in the bottom right. Revised 2026-12-07: see that date.

## 2026-12-07

- osu-rs is a practice client, not a fun client. Lazer Fun mods are out of scope.
- Speed is done when osu-rs is at least 2x to 3x better than lazer on latency, memory use, start-up and load times, measured the same way on a quiet PC. Memory use is the first speed item the user looks at.
- Settings controls for features osu-rs lacks are removed from the settings panel. Do not port greyed-out controls.
- No built-in tablet driver for now. The tablet settings section goes with the other unported settings.
- The key overlay, the key counter in normal play, is on by default. Lazer has it off.
- The stats overlay (Ctrl+F11) stays small, with its detail rows always visible beside the playfield, never over it. A lazer-style hover box is an option, not the replacement.

## 2026-12-08

- Stable screens started behind the presentation switch, alongside the lazer work. This replaces the 2026-12-04 "stable later" line and the 2026-12-05 deferral.
- The RAM goal is about 300 MB working set in Task Manager on the user's PC.
- Plays fail by default, like lazer. The No Fail mod stops the fail.
- In the key bindings panel, only the two osu! hit keys can be rebound. Lazer's other rows stay listed read-only with their defaults. Do not reopen a full rebinding panel unless the user asks.
- Esc in a replay keeps osu-rs's pause menu. Do not match lazer's instant exit.
- The output device choice applies at the next start, with Default when the saved device is missing or fails. No live switching. Do not reopen it unless the user asks.

## 2026-12-09

- The frame limiter default stays at osu-rs's own 1000 fps, not lazer's 2x refresh rate. Do not flag it again as a lazer difference.
- Volume defaults match lazer at 0.6, not 1.0.
- Delete the threaded renderer, the `sample` profiler feature, the unused manual-test examples, and the `--blocking-pace` and `--frame-latency` flags.
- Releases publish GitHub's signed draft, built by the release workflow from the tag. No local build upload.
- Push `main` to origin after each checked merge.
- Keys never press a dangerous dialog button (Enter, Space, 1-9): only the mouse hold deletes. A deliberate difference from lazer, which lets Enter press it.
- Build the six lazer settings that had no feature behind them: Show FPS (lazer's FPS counter), disable the Windows key during gameplay, confine mouse cursor, cursor sensitivity, resolution, and use hardware acceleration. Hardware acceleration only affects video in lazer, and video is out of scope, so its toggle is shown like lazer's and changes nothing.
- The game starts fullscreen (lazer starts windowed). A kept difference.
- Song select's background blur defaults to off, like lazer. Saved settings are unchanged.
- Add a fast mode for quick map hopping: one setting, off by default. It skips the intro, makes screen changes, song select and overlays instant, starts the loader as soon as the map has loaded, and shows results without the count-up. Gameplay is unchanged.
- Maintenance, Language and Exclusive audio stay in scope; do not mark them OUT. Maintenance acts only on osu-rs's own data (its scores and imported maps), never on the lazer library, which stays read-only.
- Releases ship a Linux build alongside the Windows one (user, 2026-12-11). Built by GitHub's release workflow like the Windows build, never uploaded from a local machine.
- BSD-3-Clause code may be ported when it sits in its own file with the full licence notice at the top (user, 2026-12-11, for the AMD AOCL-LibM sine, cosine and atan2 that make Linux match Windows bit for bit).

## 2026-12-12

- A native macOS build of osu-rs is in scope, with osu-rs vs lazer benchmarks on the Mac mini. Windows stays first; Mac-only code goes behind `cfg(target_os = "macos")`.
- The macOS release is unsigned: no paid Apple Developer ID and no notarization (user: "dont wanna pay"). It is ad-hoc signed (`codesign -s -`) as `osu-rs.app` inside `osu-rs-macos.zip`, built by GitHub's release workflow like the Linux zip. Players right-click the app and pick Open the first time.

## 2026-12-14

- Four lazer settings rows are OUT of the port checklist, not PORTED: Use hardware acceleration (video only), Exclusive audio mode (an osu-rs extra), Use legacy audio mode (lazer's BASS engines) and Installation (library move and Quick Actions). The proven share counts the rest.
- Star fountains (main menu, playfield, their sound and the setting) are removed: decoration a practice client does not need.

- Maintenance never deletes skins or scores: Delete ALL skins and Delete ALL scores stay disabled, and every delete dialog says only osu-rs data is touched (user: "i dont want players to delete their skins and scores on my client"). These are kept differences from lazer.
- Settings > Maintenance > Delete ALL collections leaves stable collections in place, as it leaves lazer's: it clears only osu-rs's own collections file (user, 2026-12-14).

- No way to delete or clear scores or skins exists anywhere in osu-rs, in either look: stable song select's "Clear local scores" button (and its confirmation) is gone, lazer's "Clear all local scores" and a leaderboard score's "Delete" are drawn greyed out and do nothing, and the store's per-difficulty clear, single-score delete and delete-all functions are removed. Owner: "i dont want players to delete their skins and scores on my client".

- Local profile page (user, 2026-12-14): the toolbar's user button opens it, a difference from lazer kept on purpose (lazer opens the login popover there). Total pp uses osu!'s weighting, play i of the pp-sorted list counting `0.95^i`, with no bonus pp. It counts passed plays from all three sources (osu-rs, lazer, stable), each play once, and only the best play per map enters the weighted list.
- Replay hit-error readout (user, 2026-12-15): under Presentation=Lazer with an Argon or Triangles HUD it is drawn as UR and MEAN Argon counters above the key counter (bottom right, beside the playfield; the mean counter is labelled EARLY or LATE (user, 2026-12-15) because the segmented glyphs have no sign glyphs, and there is no last-1-second figure in this look). With a horizontal meter, centre UR, last-second UR and mean just above the bar in Stable and legacy skins (user, 2026-12-16).
- Practice history (2026-12-16) uses green and red with direction markers for better and worse results. Compare with the median of matching attempts. Ties and missing values stay neutral. Timing improves as the absolute error drops.
- Replay timeline marks (user, 2026-12-15): only the coloured ticks on lazers progress bar; osu-rs's own grey difficulty graph under them is removed, in both looks (lazer's Argon/Triangles bars already draw their own graph).
- Local profile page header (user, 2026-12-15): the page's header is lazer's real `ProfileHeader` (title bar, cover, rankings and rank graph, medals/pp/play-time row, grade counts, the statistics box, centre buttons and level, bottom bar), filled from local data where it has any; online-only values show as lazer shows them with no data ("-" rankings, 0 medals/level/replays watched). The rank graph's slot carries the local pp-over-time line until there is a rank history to show.
- Hit lighting default (user, 2026-12-15): stays off for a fresh install, a difference from lazer and stable (both on) kept on purpose. Compare tests that match stable captures turn it on themselves.

## 2026-12-27

- Pure comes first. Aim for a daily offline osu!standard client with competitive input latency. Keep Practice features in the extended edition. Pause new extras, speculative speed work and major rewrites for the [gameplay comparison](GAMEPLAY-FIDELITY.md).
- Prefer verified lazer gameplay when it costs some maximum FPS. Keep menus responsive. Treat the T14 as a first-class target alongside the desktop. Reopen a performance change for a reproducible problem and check the cost in pacing, input, power and CPU use.
- Keep the event clock as the current default during the comparison. Test the previous-update clock privately with the same map and offset. Choosing a default needs the physical comparison.
