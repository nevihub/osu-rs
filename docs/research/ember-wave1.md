# Lazer differences found by Ember wave 1 (2026-12-08)

Muse Ember 1.1 compared lazer's source with our port for six PORTED rows, read-only. The orchestrator spot-checked the
starred items against the code (PROVEN by grep or reading); the rest are Ember's CERTAIN claims, still to verify while
fixing. File:line refs are Ember's; lazer paths are under `reference/upstream/osu/osu.Game/`.

## Main menu and intro (rows: main menu button sounds, intro)
1. * Every menu, button and logo sound plays twice: `Outbox::play` (`osu-lazer/src/main_menu/events.rs:63-69`) reports the
   sample and pushes `MainMenuEvent::Sound`; `osu-app/src/lazer_menu.rs` turns the event into a sound (~515) and also
   drains the same report from `p` and `self.sink` (~544-550).
2. Goodbye with `MenuVoice` off: lazer fades track to 0 over 500 ms `Out` and the game over 500 ms (`Screens/Menu/IntroScreen.cs:272-281`);
   ours always uses 3000 ms (`lazer_menu.rs:179,626-630`, `menu_screen.rs:187-194`).
3. `StopSamplePlayback` stops nothing (`button_system.rs:442-451`); lazer stops the channel (`MainMenuButton.cs:298`).
4. No 8000 ms stuck-intro safety (`IntroScreen.cs:220-235`).
5. Menu path drops `global_volume` (`lazer_menu.rs:515,545,548`; song select multiplies it, `song_select/host.rs:826`).
6. A disabled generic hover does not take the 20 ms debounce slot (`HoverSampleDebounceComponent.cs:38-42` vs `hover.rs:126-128`).

## Dialogs (rows: dialog, clear scores dialog)
1. Click outside the dialog does not dismiss it (`Overlays/DialogOverlay.cs:134-149`; PopOut then presses the last button).
2. Enter / number keys on a dangerous dialog: lazer's programmatic click runs the action (verify!); ours is a no-op (`dialog.rs:427-431`).
3. Holding the dangerous button and dragging off still confirms in ours; lazer aborts on hover lost and resumes on re-hover
   while held (`Overlays/Dialog/PopupDialogDangerousButton.cs:86-110`).
4. A second exit request while the exit dialog is open does nothing in ours; lazer calls `PerformOkAction()` (or `Flash()` for
   the dangerous variant) (`Screens/Menu/MainMenu.cs:416-421`).
5. Clear-scores body lacks the author: lazer `{Artist} - {Title} ({Author}) [{Difficulty}]` (`Beatmaps/BeatmapInfoExtensions.cs:29,65`);
   ours `host.rs:324-332`.
6. Dangerous tick: ours also needs the rounded tenth to rise (`dialog.rs:506-513`); lazer ticks on any non-decreasing change 40 ms apart.

## Results (rows: retry and back, expanded panel)
1. Hotkey retry is a full normal retry in ours; lazer `Restart(true)`: no 100 ms results fade, loader quick restart (black layer,
   intro skipped) (`Screens/Ranking/ResultsScreen.cs:219-225,418-419`, `Screens/Play/PlayerLoader.cs:555,586-611`).
2. * After a watched replay ours shows a retry button (`lazer_flow.rs:736` always `allow_retry: true`); lazer `AllowRetry = isAutoplayPlayback`
   (`Screens/Play/ReplayPlayer.cs:160-165`) but the hotkey still works.
3. Ctrl+R (second QuickRetry binding) missing; * QuickExit (Ctrl+~, exits results at once) missing.
4. * pp row always dimmed: host passes `grants_performance_points: false` (`menu_screen.rs:900`); lazer dims only for unranked
   map, unranked mod or fail, with a tooltip (`Expanded/Statistics/PerformanceStatistic.cs:66-93`).
5. Expanded panel star rating ignores the score's mods (`ExpandedPanelMiddleContent.cs:67-72,136-140`).
6. Retry tooltip "retry"/"replay" missing; difficulty icon extended tooltip missing; `Results/score-panel-focus` never panned
   (`ScorePanel.cs:225-229`); entering background fade uses OutQuint in ours, none in lazer (`ResultsScreen.cs:400`);
   "Played on" ignores a 24-hour setting change; equal-score tie-break by online ID.

## Song select footer and context menu
1. Right-click on a beatmap panel opens no context menu in ours (lazer: `Graphics/Cursor/OsuContextMenuContainer`, items per
   panel in `SoloSongSelect.cs:65-97`, `PanelBeatmapSet.cs:228-284`); our `ContextMenu` is only on score rows and presets.
2. Context menu: no submenus, Escape does not close it, no `UI/menu-open-select`/`menu-open`/`menu-close`/`menu-sub-open`
   samples, not clamped to the screen, over-250 px menus not scrollable, reopening restarts the open animation.
3. * Failed random / rewind plays no `UI/generic-error` (`Screens/Select/SongSelect.cs:181,372-384`).
4. No footer flash on right-click rewind or F2 / Shift+F2 (`FooterButtonRandom.cs:123-147`).
5. Spin/select sounds play with no prior selection, where lazer is silent (`BeatmapCarousel.cs:1021-1023,1143-1152`).

## Fail and retry overlay (rows: fail sound, retry hotkey overlay, break and fail audio)
1. Quick retry does nothing during the 2.5 s fail sweep in ours (`app.rs:1559-1560,2131`); lazer allows it.
2. No hold-to-exit overlay on QuickExit in play (`Screens/Play/HotkeyExitOverlay.cs`, `Player.cs:334-343`).
3. Re-pressing during the hold's release drain restarts from zero (known shortcut, `play_keys.rs:56-62`); lazer continues.
4. `stop_fail_effect()` has no caller; the stable presentation has no fail sweep or sound.
Break audio: no difference (neither side changes the track in breaks).

## Player loader (test 2)
1. * Preview music stops ~650 ms into the loader (`game.rs:1084-1087` `release_audio`); lazer keeps it to the push (known shortcut).
2. Back restarts the preview from the preview point; lazer keeps playing the same track.
3. * `UI/screen-back` and `SongSelect/confirm-selection` never play (being fixed 2026-12-08).
4. Retry's `Gameplay/restart` sample never plays (the app never calls `resume()`).
