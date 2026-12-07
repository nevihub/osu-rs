# Play-test checklist

A person plays through this list before each GitHub release, on the release build (the setup file or the portable zip, not a development build). The automated tests compare rules, layouts and pixels with lazer's own output; this list catches what they cannot: how input feels, sound, crashes on a real library and skin, and screens joined in a real session. It takes about 20 minutes.

Write down the version, the PC (CPU, GPU, Windows version, monitor refresh) and the skin. For each line, mark it pass or write what happened. A crash, a wrong judgement or a sound out of time blocks the release.

## Start

- [ ] The installer runs and the game starts from the Start menu shortcut.
- [ ] On a PC without lazer: the first launch shows the download screen with its progress, speed and time left, then the main menu.
- [ ] With lazer: the library, collections and the selected skin load; launch to the main menu takes about a second.

## Menus

- [ ] Main menu: the logo pulses with the music, every button responds, the volume keys and the volume overlay work.
- [ ] Song select: search, sort and group; wheel and left-drag scrolling; right-mouse absolute scroll; random; the details panel and the local leaderboard.
- [ ] Mod select: pick mods, the customisation panel, dropdowns, text boxes, presets.
- [ ] Settings (both panels): change audio offset, dim and skin; the change shows at once and survives a restart. The tablet section is greyed out.

## Play

- [ ] Player loader: the settings pane, the offset graph after a play, the loading fade.
- [ ] A full map with the player's own skin: circles, sliders (repeats, ticks, follow circle), spinners, follow points, cursor and trail look right.
- [ ] Hit sounds play on time; hold and release on sliders feels like lazer; keyboard and mouse buttons both work.
- [ ] The same map in the Stable presentation.
- [ ] Pause, resume (with the resume circle), restart, quick retry by holding the key, quit.
- [ ] Practice tools: speed down and up (pitch kept and not), seek, section loop, offset keys, difficulty overrides.
- [ ] Fail with No Fail off: the fail animation and sound, then the fail screen.
- [ ] Ctrl+F11: the small FPS box, its details on hover; nothing covers the playfield.

## After play

- [ ] Results: score, accuracy, pp, the statistics panel with the timing chart and the spinner rows, replay watch.
- [ ] The score shows on the song select leaderboard after going back.
- [ ] Alt-tab during play and in the menu, windowed and fullscreen; the game comes back drawing and with sound.

## Updates

- [ ] Settings: check for updates finds the new release; the update installs and the game restarts on it.

Report problems as GitHub issues with the diagnostics log (Ctrl+Shift+D writes it).
