# Play-test checklist

A person plays through this list before each GitHub release, on the release build (the setup file or the portable zip, not a development build). The automated tests compare rules, layouts and pixels with lazer's own output; this list catches what they cannot: how input feels, sound, crashes on a real library and skin, and screens joined in a real session. It takes about 25 minutes.

Write down the version, the PC (CPU, GPU, Windows version, monitor refresh, audio device and mode), the input device (mouse, tablet, keyboard) and the skin. For each line, mark it pass or write what happened, with the map, the map time and what you did. A crash, a wrong judgement or a sound out of time blocks the release.

## Test maps

Use the same maps each time so results compare between releases: one map with repeat sliders, slider ticks, a spinner and a break (for the full play), and one short hard map (for retry and practice tools). Write their names in the report.

## Start (each starting state on its own)

- [ ] Installer, fresh: with no `%APPDATA%\osu-rs` and no `%LOCALAPPDATA%\osu-rs`, the setup file installs and the game starts from the Start menu shortcut.
- [ ] Portable, fresh: the zip unpacks to a new folder and `osu-rs.exe` starts from there.
- [ ] On a PC without lazer and an empty `%LOCALAPPDATA%\osu-rs`: the first launch shows the download screen with its progress, speed and time left, then the main menu. Pull the network cable halfway once: the screen says what failed, and Enter retries after reconnecting. The next launch works offline.
- [ ] With lazer: the library, collections and the selected skin load, and the main menu shows within 2 seconds of the window opening.

## Menus

- [ ] Main menu: the logo pulses with the music, every button responds, the volume keys and the volume overlay work.
- [ ] Song select: search, sort and group; wheel and left-drag scrolling; right-mouse absolute scroll; random; the details panel and the local leaderboard.
- [ ] Mod select: pick mods, the customisation panel, dropdowns, text boxes, presets.
- [ ] Settings (both panels): change audio offset, dim and skin; the change shows at once and survives a restart. The tablet section is greyed out (tablets work through the Windows driver).

## Play

- [ ] Player loader: the settings pane, the offset graph after a play, the loading fade.
- [ ] Clean play of the full test map with the player's own skin, no seeking or speed change: circles, sliders (repeats, ticks, follow circle), the spinner, follow points, the cursor and trail look right, and the break shows. With Hidden on, the same map once more.
- [ ] Hit sounds play on time; holding and releasing sliders feels like lazer; keyboard keys and mouse buttons both work. With a tablet: aim lands where the pen points, also after alt-tab and after switching windowed and fullscreen.
- [ ] The same map in the Stable presentation (the look only; the Stable rules setting is a separate check: note which it was).
- [ ] Pause, resume (with the resume circle), restart, quick retry by holding the key, quit.
- [ ] Assisted play on the short map: speed down and up (pitch kept and not), seek, section loop, offset keys, difficulty overrides. Write down what the results and the leaderboard show for it: a play that skipped objects must not look like a normal full score.
- [ ] After the assisted play, retry and play the short map clean: it saves as a normal score.
- [ ] Fail with No Fail off: the fail animation and sound, then the fail screen.
- [ ] Ctrl+F11: only the small FPS box shows in the bottom right corner; the hit objects, score, combo and health bar stay visible. Its details show while the mouse is on the box.

## After play

- [ ] Results of the clean play: score, accuracy, pp, the statistics panel with the timing chart and the spinner rows; watching its replay shows the same play.
- [ ] Both clean scores show on the song select leaderboard, and still do after closing and restarting the game.
- [ ] Alt-tab during play (while holding a key) and in the menu, windowed and fullscreen: the game comes back drawing, with sound, and the held key does not stay stuck.

## Updates

- [ ] Install the previous release, then: Settings, check for updates finds this release, installs it, and the game restarts on it (the version shows in settings). Settings, scores and the library are kept. Do this for the setup install and for the portable folder.
- [ ] On this release, check for updates says it is up to date.

## Reporting

Report problems as GitHub issues. Each run writes its diagnostics log to `%APPDATA%\osu-rs\diagnostics\run-<date-time>.json`; attach the newest one. Ctrl+Shift+D in a menu or on the pause screen writes it and shows the folder; during play it does nothing, so pause first. After a crash the message box shows the error: copy its text into the report.
